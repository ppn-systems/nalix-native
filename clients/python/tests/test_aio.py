"""`nalix.aio` against a real Nalix host."""

import asyncio
import gc
import threading
import time
from collections.abc import Coroutine
from typing import Any

import pytest

from nalix import NalixError, Packet, StatusCode, aio

from packets import CountPacket, EchoPacket


def run(main: Coroutine[Any, Any, None]) -> None:
    asyncio.run(asyncio.wait_for(main, 30))


def test_cancelled_calls_do_not_hold_up_others(url: str) -> None:
    async def main() -> None:
        async with aio.Session(url, max_concurrency=2) as session:
            for _ in range(3):
                for call in (session.request(Packet(0x0300), timeout=20), session.wait_for(0x0300, timeout=20)):
                    with pytest.raises(asyncio.TimeoutError):
                        await asyncio.wait_for(call, 0.05)
            started = time.monotonic()
            await session.ping()
            assert time.monotonic() - started < 3

    run(main())


def test_a_filter_may_raise_anything(url: str) -> None:
    async def main() -> None:
        def stop(_: object) -> bool:
            raise StopIteration

        async with aio.Session(url) as session:
            with pytest.raises(RuntimeError):
                await asyncio.wait_for(session.request(EchoPacket(b"1"), EchoPacket, matches=stop), 5)

    run(main())


def test_after_the_end(url: str) -> None:
    async def main() -> None:
        async with aio.Session(url, max_concurrency=2) as session:
            cancelled = session.channel(0x0300)
            cancelled.cancel()
            left = session.channel(0x0300)
            for _ in range(5):
                async for item in await session.stream(CountPacket(100), CountPacket):
                    if item.value == 3:
                        break
            calls: list[Coroutine[Any, Any, object]] = [session.request(Packet(0x0300), timeout=20) for _ in range(4)]
            waiting = [asyncio.ensure_future(call) for call in calls]
            await asyncio.sleep(0.1)
        calls = [session.ping(), cancelled.receive(), left.receive()]
        waiting += [asyncio.ensure_future(call) for call in calls]
        for result in await asyncio.gather(*waiting, return_exceptions=True):
            assert isinstance(result, NalixError) and result.code is StatusCode.CANCELLED
        with pytest.raises(NalixError):
            session.channel(0x0300)

    run(main())
    gc.collect()
    time.sleep(0.2)
    assert not [thread for thread in threading.enumerate() if thread.name.startswith("nalix-aio")]


def test_waiting_for_a_reconnect(url: str) -> None:
    async def main() -> None:
        session = aio.Session("tcp://127.0.0.1:1")
        with pytest.raises(NalixError, match="not connected"):
            await session.wait_until_ready()
        with pytest.raises(ValueError):
            await session.wait_until_ready(-1)
        await session.close()
        async with aio.Session(url) as session:
            await session.wait_until_ready(0)

    run(main())


def test_hooks_must_not_be_coroutines() -> None:
    async def log_in(_: object) -> None: ...

    with pytest.raises(TypeError, match="on_reauthenticate"):
        aio.Session("tcp://127.0.0.1:1", on_reauthenticate=log_in)
