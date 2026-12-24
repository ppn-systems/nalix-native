"""Against a real Nalix host: `../../tests/with-interop-host.sh python -m pytest`."""

import asyncio
import contextlib
import os
import socket
import sys
import threading
from concurrent.futures import ThreadPoolExecutor
from typing import Any

import pytest

import nalix
from nalix import NalixError, Packet, Session, StatusCode, aio

from packets import CountPacket, EchoPacket


class Broken(EchoPacket):
    @classmethod
    def decode(cls, data: bytes) -> EchoPacket:
        raise ValueError("no such luck")


def echo(session: Session, data: bytes) -> None:
    assert session.request(EchoPacket(data), EchoPacket).data == data


def test_requests(session: Session) -> None:
    for size in (0, 1, 500, 20_000, 500_000):
        echo(session, os.urandom(size))
        echo(session, b"a" * size)
    raw = session.request(Packet(0x7201, b"\x02\x00\x00\x00hi"))
    assert raw.payload == b"\x02\x00\x00\x00hi"
    assert session.request(EchoPacket(b"1"), 0x7201).payload == b"\x01\x00\x00\x001"
    assert session.request(EchoPacket(b"yes"), EchoPacket, matches=lambda e: e.data == b"yes").data == b"yes"


def test_failures_reach_the_caller(session: Session) -> None:
    with pytest.raises(NalixError) as failure:
        session.request(EchoPacket(b"1"), Broken)
    assert failure.value.code is StatusCode.DATA_LOSS
    assert isinstance(failure.value.__cause__, ValueError)
    with pytest.raises(NalixError) as failure:
        session.request(EchoPacket(b"1"), CountPacket, timeout=0.1)
    assert failure.value.code is StatusCode.DEADLINE_EXCEEDED
    with pytest.raises(ZeroDivisionError):
        session.request(EchoPacket(b"1"), EchoPacket, matches=lambda _: 1 / 0 > 0)
    with pytest.raises(ZeroDivisionError):
        session.collect(CountPacket(3), CountPacket, is_end=lambda _: 1 / 0 > 0)
    echo(session, b"still works")


def test_streams(session: Session) -> None:
    assert [item.value for item in session.stream(CountPacket(200), CountPacket)] == list(range(200))
    assert [item.value for item in session.collect(CountPacket(200), CountPacket)] == list(range(200))
    raw = session.stream(CountPacket(3), 0x7202, is_end=lambda p: p.payload[4] == 1)
    assert [p.payload[0] for p in raw] == [0, 1, 2]
    for item in session.stream(CountPacket(1000), CountPacket):
        if item.value == 5:
            break
    with pytest.raises(NalixError) as failure:
        list(session.stream(EchoPacket(), CountPacket, inactivity_timeout=0.1))
    assert failure.value.code is StatusCode.DEADLINE_EXCEEDED
    echo(session, b"after")


def test_many_threads(session: Session) -> None:
    with ThreadPoolExecutor(16) as threads:
        assert all(threads.map(lambda i: session.request(EchoPacket(b"%d" % i), EchoPacket).data == b"%d" % i, range(2000)))


def test_filters_in_python_do_not_lock_up(session: Session) -> None:
    """A filter waits for the GIL under a lock of the client; no call may wait for that lock while it holds the GIL."""
    stop = threading.Event()

    def poll() -> None:
        while not stop.is_set():
            session.channel(0x0300)
            assert session.is_connected
            session.on_ready(lambda: None).unsubscribe()
            nalix.Session("tcp://127.0.0.1:1").on_ready(lambda: None)

    pollers = [threading.Thread(target=poll) for _ in range(3)]
    for thread in pollers:
        thread.start()
    for i in range(200):
        data = b"%d" % i
        assert session.request(EchoPacket(data), EchoPacket, matches=lambda e: e.data == data).data == data
    stop.set()
    for thread in pollers:
        thread.join(5)
        assert not thread.is_alive()


def test_protocol(session: Session, url: str) -> None:
    assert 0 < session.ping() < 5
    assert abs(session.sync_time().offset) < 5
    session.rekey()
    echo(session, b"new key")
    session.update_cipher(nalix.CipherSuite.SALSA20_POLY1305)
    echo(session, b"new cipher")
    state = session.state
    assert state.is_encrypted and state.can_resume and state.suite is nalix.CipherSuite.SALSA20_POLY1305
    session.disconnect()

    following = Session(url, state=session.state, server_public_key=state.trusted_server_key, allow_tofu=False)
    assert following.connect_with_resume() == (True, nalix.ProtocolReason.NONE)
    with following:
        echo(following, b"resumed")
    other = Session(url, server_public_key=bytes(32), allow_tofu=False)
    with pytest.raises(NalixError) as failure:
        other.connect_with_resume()
    assert failure.value.code is StatusCode.UNAUTHENTICATED


def test_callback_exceptions_are_reported(url: str, monkeypatch: pytest.MonkeyPatch) -> None:
    reported = threading.Event()
    causes: list[Any] = []

    def report(unraisable: Any) -> None:
        causes.append(unraisable.exc_type)
        reported.set()

    monkeypatch.setattr(sys, "unraisablehook", report)
    keys: list[bytes] = []
    session = Session(url, on_server_key_trusted=keys.append)
    session.on_ready(lambda: 1 / 0)
    with session:
        assert reported.wait(5)
        echo(session, b"goes on")
    assert causes == [ZeroDivisionError]
    assert keys == [session.state.trusted_server_key]


class Relay:
    """Stands between a session and the host, to cut the connection."""

    def __init__(self, url: str) -> None:
        host, port = url.split("//")[1].split("/")[0].split(":")
        self._target = (host, int(port))
        self._listener = socket.create_server(("127.0.0.1", 0))
        self._sockets: list[socket.socket] = []
        self.url = url.replace(f":{port}", f":{self._listener.getsockname()[1]}")
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        while True:
            near, _ = self._listener.accept()
            far = socket.create_connection(self._target)
            self._sockets += [near, far]
            for source, sink in ((near, far), (far, near)):
                threading.Thread(target=self._copy, args=(source, sink), daemon=True).start()

    @staticmethod
    def _copy(source: socket.socket, sink: socket.socket) -> None:
        with contextlib.suppress(OSError):
            while data := source.recv(65536):
                sink.sendall(data)

    def cut(self) -> None:
        for each in self._sockets:
            each.shutdown(socket.SHUT_RDWR)
        self._sockets.clear()


@pytest.mark.filterwarnings("ignore::pytest.PytestUnraisableExceptionWarning")
def test_reconnects_and_their_hooks(url: str) -> None:
    relay = Relay(url)
    calls: list[str] = []

    def on_resumed(session: Session) -> None:
        calls.append("resumed")
        echo(session, b"from the hook")
        if len(calls) == 1:
            raise RuntimeError("once")  # a failed attempt, the next one follows

    with Session(relay.url, auto_reconnect=True, reconnect_interval=0.01, on_resumed=on_resumed) as session:
        lost = threading.Event()
        session.on_disconnected(lambda _: lost.set())
        relay.cut()
        assert lost.wait(5)
        echo(session, b"waits for the hook")
        assert calls == ["resumed", "resumed"]


def test_asyncio(url: str) -> None:
    async def main() -> None:
        ready = asyncio.Event()

        async def on_ready() -> None:
            ready.set()

        session = aio.Session(url, max_concurrency=8)
        session.on_ready(on_ready)
        async with session:
            await ready.wait()
            replies = await asyncio.gather(*(session.request(EchoPacket(b"%d" % i), EchoPacket) for i in range(200)))
            assert [int(reply.data) for reply in replies] == list(range(200))
            assert [item.value async for item in await session.stream(CountPacket(50), CountPacket)] == list(range(50))
            assert len(await session.collect(CountPacket(50), CountPacket)) == 50

            # Quiet channels take no thread from the requests, and a cancelled one ends.
            channels = [session.channel(0x0300) for _ in range(12)]
            waits = [asyncio.ensure_future(channel.receive()) for channel in channels]
            await asyncio.sleep(0)
            assert await session.ping() < 5
            for wait in waits:
                wait.cancel()
            await asyncio.gather(*waits, return_exceptions=True)
            with pytest.raises((NalixError, RuntimeError)):
                await channels[0].receive()

    asyncio.run(asyncio.wait_for(main(), 30))
