"""The calls NxProto generates from the interface `IInterop` of tests/Nalix.InteropHost, against that host."""

import asyncio

import pytest

import nalix
from nalix import aio

from packets import CountPacket, EchoPacket
from packets_client import AsyncInteropClient, InteropClient


def test_calls_that_block(session: nalix.Session) -> None:
    interop = InteropClient(session)
    assert interop.echo(EchoPacket(b"hello")).data == b"hello"
    assert [item.value for item in interop.count(CountPacket(3), inactivity_timeout=5.0)] == [0, 1, 2]

    echoes = session.channel(EchoPacket)
    assert interop.post(EchoPacket(b"posted"), encrypt=True) > 0
    assert echoes.receive(5.0).data == b"posted"

    with pytest.raises(nalix.NalixError) as failure:
        interop.echo(EchoPacket(b"hello"), matches=lambda _: False, timeout=0.1)
    assert failure.value.code is nalix.StatusCode.DEADLINE_EXCEEDED


def test_calls_that_are_awaited(url: str) -> None:
    async def run() -> None:
        async with aio.Session(url) as session:
            interop = AsyncInteropClient(session)
            assert (await interop.echo(EchoPacket(b"hello"), timeout=5.0)).data == b"hello"
            assert [item.value async for item in await interop.count(CountPacket(3))] == [0, 1, 2]

            echoes = session.channel(EchoPacket)
            assert interop.post(EchoPacket(b"posted")) > 0
            assert (await echoes.receive(5.0)).data == b"posted"
            echoes.cancel()

    asyncio.run(run())
