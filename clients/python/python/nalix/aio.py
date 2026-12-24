"""The session for `asyncio`.

>>> async with nalix.aio.Session("wss://example.com/ws/") as session:
...     reply = await session.request(nalix.Packet(0x0200, b"hello"))

The client works on threads of its own; what waits here waits for them. Cancelling a call stops waiting for it, but does
not take back what was sent.
"""

from __future__ import annotations

import asyncio
import contextlib
import functools
import inspect
import sys
import time
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from types import TracebackType
from typing import TYPE_CHECKING, Any, Generic, TypeVar, overload

from . import _nalix
from ._types import (
    ConnectivityState,
    ConnectOutcome,
    HandshakeResult,
    NalixError,
    ProtocolReason,
    StatusCode,
    TimeSyncResult,
)

if TYPE_CHECKING:
    from ._nalix import Message, Packet, PacketType, SessionState, Subscription

__all__ = ["PacketChannel", "PacketStream", "Session"]

_PIECE = 0.5

T = TypeVar("T")
H = TypeVar("H")


async def _on(threads: ThreadPoolExecutor, call: Callable[[], T]) -> T:
    """Awaits a call that blocks."""

    def run() -> T:
        try:
            return call()
        except StopIteration as e:  # of a filter; it cannot pass through a future
            raise RuntimeError("A filter raised StopIteration") from e

    return await asyncio.get_running_loop().run_in_executor(threads, run)


class _Reader(Generic[T]):
    """Reads on a thread of its own, so that a quiet stream never takes one from the requests."""

    def __init__(self, source: Any) -> None:
        self._source = source
        self._thread = ThreadPoolExecutor(1, "nalix-aio-reader")

    async def _read(self, call: Callable[[], Any]) -> Any:
        try:
            return await _on(self._thread, call)
        except asyncio.CancelledError:
            self.cancel()
            raise

    def cancel(self) -> None:
        """Ends it. A waiting read fails with CANCELLED."""
        self._source.cancel()


class PacketStream(_Reader[T]):
    """The replies to one request, for `async for`."""

    def __aiter__(self) -> PacketStream[T]:
        return self

    async def __anext__(self) -> T:
        end = object()  # StopIteration cannot pass through a future
        item = await self._read(lambda: next(self._source, end))
        if item is end:
            raise StopAsyncIteration
        return item  # type: ignore[no-any-return]


class PacketChannel(_Reader[T]):
    """Pushed packets, queued until they are read. It ends when the connection does: open another after a reconnect.

    Cancelling a waiting `receive`, as `asyncio.wait_for` does, ends the channel; use its `timeout` instead.
    """

    async def receive(self, timeout: float | None = None) -> T:
        return await self._read(lambda: self._source.receive(timeout))  # type: ignore[no-any-return]

    def try_receive(self) -> T | None:
        """The next packet if one is waiting."""
        return self._source.try_receive()  # type: ignore[no-any-return]

    def __aiter__(self) -> PacketChannel[T]:
        return self

    async def __anext__(self) -> T:
        return await self.receive()


class Session:
    """A `nalix.Session` whose calls are awaited. It takes the same options and belongs to one event loop.

    Callbacks run on the event loop and may be coroutine functions. `on_resumed` and `on_reauthenticate` are the
    exception: they are plain functions that get the blocking `nalix.Session`, on the thread that reconnects, because
    everyone else has to wait until they are done. At most `max_concurrency` calls wait at a time, further ones queue.
    A session that was closed cannot be used again.
    """

    def __init__(self, url: str, *, max_concurrency: int = 64, **options: Any) -> None:
        if options.get("on_server_key_trusted") is not None:
            options["on_server_key_trusted"] = self._forward(options["on_server_key_trusted"])
        for name in ("on_resumed", "on_reauthenticate"):
            if inspect.iscoroutinefunction(options.get(name)):
                raise TypeError(f"{name} gets the blocking session and must be a plain function")
        if max_concurrency < 1:
            raise ValueError("max_concurrency must be at least 1")
        self._session = _nalix.Session(url, **options)
        # The thread of a cancelled call goes on until the call is done. It must not hold up others, so the calls are
        # counted here and not by the pool.
        self._slots = asyncio.Semaphore(max_concurrency)
        self._threads = ThreadPoolExecutor(sys.maxsize, "nalix-aio")
        self._closed = False
        self._loop: asyncio.AbstractEventLoop | None = None
        self._tasks: set[asyncio.Future[Any]] = set()

    async def _run(self, call: Callable[..., T], *arguments: Any, **options: Any) -> T:
        self._loop = asyncio.get_running_loop()
        async with self._slots:
            self._check_open()
            return await _on(self._threads, functools.partial(call, *arguments, **options))

    def _check_open(self) -> None:
        if self._closed:
            raise NalixError(StatusCode.CANCELLED, "The session is closed", ProtocolReason.CANCELLED)

    def _forward(self, callback: Callable[..., Any]) -> Callable[..., None]:
        """`callback` as one that a thread of the client may call."""

        def start(*arguments: Any) -> None:
            result = callback(*arguments)
            if inspect.isawaitable(result):
                task = asyncio.ensure_future(result)
                self._tasks.add(task)  # the loop itself keeps only a weak reference
                task.add_done_callback(self._tasks.discard)

        def forward(*arguments: Any) -> None:
            if self._loop is not None:
                with contextlib.suppress(RuntimeError):  # the loop is closed: nobody is left to call
                    self._loop.call_soon_threadsafe(start, *arguments)

        return forward

    async def __aenter__(self) -> Session:
        if not self.is_connected:
            try:
                await self.connect_with_resume()
            except BaseException:
                await self.close()
                raise
        return self

    async def __aexit__(
        self, type: type[BaseException] | None, value: BaseException | None, traceback: TracebackType | None
    ) -> None:
        await self.close()

    async def connect(self) -> None:
        await self._run(self._session.connect)

    async def connect_with_resume(self) -> ConnectOutcome:
        return await self._run(self._session.connect_with_resume)

    async def handshake(self) -> HandshakeResult:
        return await self._run(self._session.handshake)

    async def resume(self) -> ProtocolReason:
        return await self._run(self._session.resume)

    async def wait_until_ready(self, timeout: float | None = None) -> None:
        timeout = float("inf") if timeout is None else timeout
        if not timeout >= 0:
            raise ValueError(f"{timeout} is no duration in seconds")
        deadline = time.monotonic() + timeout
        while True:
            # In pieces, so that a cancelled call gives its thread back.
            started = time.monotonic()
            piece = min(deadline - started, _PIECE)
            try:
                return await self._run(self._session.wait_until_ready, max(piece, 0.0))
            except NalixError:
                # Only a wait that ran out is repeated: the client reports at once that nothing is reconnecting.
                if piece < _PIECE or time.monotonic() - started < piece:
                    raise

    async def disconnect(self) -> None:
        await self._apart(self._session.disconnect)

    async def disconnect_gracefully(self, reason: int = 0) -> None:
        await self._apart(functools.partial(self._session.disconnect_gracefully, reason))

    async def close(self) -> None:
        """Disconnects and removes all callbacks. Calls that still wait fail with CANCELLED."""
        self._closed = True  # first, because the end of the calls that wait makes room for those that queue
        try:
            await self._apart(self._session.close)
        finally:
            self._threads.shutdown(wait=False)

    async def _apart(self, call: Callable[[], None]) -> None:
        """Disconnecting ends the calls that wait, so it must not queue behind them."""
        self._loop = asyncio.get_running_loop()
        thread = ThreadPoolExecutor(1, "nalix-aio-close")
        try:
            await self._loop.run_in_executor(thread, call)
        finally:
            thread.shutdown(wait=False)

    @property
    def is_connected(self) -> bool:
        return self._session.is_connected

    @property
    def connectivity(self) -> ConnectivityState:
        return self._session.connectivity

    @property
    def state(self) -> SessionState:
        return self._session.state

    def send(self, message: Packet | Message, *, encrypt: bool | None = None) -> int:
        """Queues a packet and returns its sequence id. It does not wait, so it is not awaited."""
        return self._session.send(message, encrypt=encrypt)

    def send_control(self, control_type: int, reason: int = 0) -> int:
        return self._session.send_control(control_type, reason)

    @overload
    async def request(self, message: Packet | Message, reply: int | type[Packet] | None = None, **options: Any) -> Packet: ...
    @overload
    async def request(self, message: Packet | Message, reply: PacketType[T], **options: Any) -> T: ...
    async def request(self, message: Packet | Message, reply: Any = None, **options: Any) -> Any:
        """Sends a packet and waits for its reply. The options are those of `nalix.Session.request`."""
        return await self._run(self._session.request, message, reply, **options)

    @overload
    async def stream(self, message: Packet | Message, items: int | type[Packet], **options: Any) -> PacketStream[Packet]: ...
    @overload
    async def stream(self, message: Packet | Message, items: PacketType[T], **options: Any) -> PacketStream[T]: ...
    async def stream(self, message: Packet | Message, items: Any, **options: Any) -> PacketStream[Any]:
        """`async for item in await session.stream(query, Item)`. The options are those of `nalix.Session.stream`."""
        return PacketStream(await self._run(self._session.stream, message, items, **options))

    @overload
    async def collect(self, message: Packet | Message, items: int | type[Packet], **options: Any) -> list[Packet]: ...
    @overload
    async def collect(self, message: Packet | Message, items: PacketType[T], **options: Any) -> list[T]: ...
    async def collect(self, message: Packet | Message, items: Any, **options: Any) -> list[Any]:
        """Receives a whole stream. The options are those of `nalix.Session.collect`."""
        return await self._run(self._session.collect, message, items, **options)

    async def request_with_streams(
        self, message: Packet | Message, header: PacketType[H], *items: PacketType[Any], timeout: float = 5.0
    ) -> tuple[H, list[list[Any]]]:
        return await self._run(self._session.request_with_streams, message, header, *items, timeout=timeout)

    @overload
    async def wait_for(
        self, source: int | type[Packet], matches: Callable[[Packet], bool] | None = None, *, timeout: float
    ) -> Packet: ...
    @overload
    async def wait_for(
        self, source: PacketType[T], matches: Callable[[T], bool] | None = None, *, timeout: float
    ) -> T: ...
    async def wait_for(self, source: Any, matches: Any = None, *, timeout: float) -> Any:
        """Waits for a pushed packet. `matches` runs on another thread."""
        # Opened here, so that nothing is missed until a thread is free.
        channel = self._session.channel(source)
        try:
            return await self._run(self._session._wait_for, channel, matches, timeout)
        except asyncio.CancelledError:
            channel.cancel()
            raise

    @overload
    def channel(self, source: int | type[Packet], capacity: int | None = None) -> PacketChannel[Packet]: ...
    @overload
    def channel(self, source: PacketType[T], capacity: int | None = None) -> PacketChannel[T]: ...
    def channel(self, source: Any, capacity: int | None = None) -> PacketChannel[Any]:
        """Queues pushed packets for reading. When `capacity` packets are waiting the oldest is dropped."""
        self._check_open()
        return PacketChannel(self._session.channel(source, capacity))

    async def ping(self, timeout: float = 5.0) -> float:
        return await self._run(self._session.ping, timeout)

    async def sync_time(self, timeout: float = 5.0) -> TimeSyncResult:
        return await self._run(self._session.sync_time, timeout)

    async def rekey(self, timeout: float = 5.0) -> None:
        await self._run(self._session.rekey, timeout)

    async def update_cipher(self, suite: int, timeout: float = 5.0) -> None:
        await self._run(self._session.update_cipher, suite, timeout)

    @overload
    def on(self, source: int | type[Packet], callback: Callable[[Packet], object]) -> Subscription: ...
    @overload
    def on(self, source: PacketType[T], callback: Callable[[T], object]) -> Subscription: ...
    def on(self, source: Any, callback: Callable[[Any], object]) -> Subscription:
        return self._session.on(source, self._forward(callback))

    @overload
    def once(self, source: int | type[Packet], callback: Callable[[Packet], object]) -> Subscription: ...
    @overload
    def once(self, source: PacketType[T], callback: Callable[[T], object]) -> Subscription: ...
    def once(self, source: Any, callback: Callable[[Any], object]) -> Subscription:
        return self._session.once(source, self._forward(callback))

    def on_disconnected(self, callback: Callable[[NalixError], object]) -> Subscription:
        return self._session.on_disconnected(self._forward(callback))

    def on_error(self, callback: Callable[[NalixError], object]) -> Subscription:
        return self._session.on_error(self._forward(callback))

    def on_state_change(self, callback: Callable[[ConnectivityState], object]) -> Subscription:
        return self._session.on_state_change(self._forward(callback))

    def on_ready(self, callback: Callable[[], object]) -> Subscription:
        return self._session.on_ready(self._forward(callback))
