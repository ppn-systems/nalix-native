"""Threads, signals, processes and the garbage collector: what a client with threads of its own can get wrong in Python."""

import gc
import math
import multiprocessing
import os
import signal
import socket
import subprocess
import sys
import textwrap
import threading
import time
import weakref
from collections.abc import Callable
from typing import Any

import pytest

import nalix
from nalix import NalixError, Packet, Session, StatusCode

from packets import CountPacket, EchoPacket


class Silent:
    """A server that accepts one connection and never reads or answers."""

    def __init__(self) -> None:
        self._listener = socket.create_server(("127.0.0.1", 0))
        self.address = self._listener.getsockname()
        self.url = f"tcp://127.0.0.1:{self.address[1]}"
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        self._accepted = self._listener.accept()


@pytest.fixture
def silent() -> Silent:
    return Silent()


WAITS: dict[str, Callable[[Session], object]] = {
    "request": lambda s: s.request(Packet(0x0300), timeout=30),
    "collect": lambda s: s.collect(Packet(0x0300), CountPacket, timeout=30),
    "streams": lambda s: s.request_with_streams(Packet(0x0300), EchoPacket, CountPacket, timeout=30),
    "stream": lambda s: list(s.stream(Packet(0x0300), CountPacket)),
    "wait_for": lambda s: s.wait_for(EchoPacket, lambda _: True, timeout=30),
    "ping": lambda s: s.ping(30),
    "handshake": lambda s: s.handshake(),
}


@pytest.mark.skipif(sys.platform == "win32", reason="needs signals")
@pytest.mark.parametrize("wait", WAITS.values(), ids=WAITS.keys())
def test_ctrl_c_ends_every_wait(silent: Silent, wait: Callable[[Session], object]) -> None:
    session = Session(silent.url)
    session.connect()
    threading.Timer(0.2, os.kill, (os.getpid(), signal.SIGINT)).start()
    started = time.monotonic()
    with pytest.raises(KeyboardInterrupt):
        wait(session)
    assert time.monotonic() - started < 3


def test_with_closes_when_it_cannot_connect(silent: Silent) -> None:
    session = Session(silent.url, connect_timeout=0.2)
    with pytest.raises(NalixError):
        session.__enter__()
    assert not session.is_connected


@pytest.mark.skipif(sys.platform != "linux", reason="needs TCP_USER_TIMEOUT")
def test_a_connection_that_times_out_ends_streams_and_channels(silent: Silent) -> None:
    """Its error has the code of a quiet moment, which must neither look like the end of the stream nor be waited out."""
    session = Session(silent.url)
    session.connect()
    for name in os.listdir("/proc/self/fd"):
        try:
            with socket.socket(fileno=os.dup(int(name))) as each:
                if each.getpeername() == silent.address:
                    each.setsockopt(socket.IPPROTO_TCP, 18, 300)
                    each.setsockopt(socket.SOL_SOCKET, socket.SO_SNDBUF, 8_000_000)
        except OSError:
            continue
    channel = session.channel(0x0300)
    stream = session.stream(Packet(0x0300), CountPacket)
    for _ in range(6):
        session.send(Packet(0x0300, os.urandom(200_000)))  # fills the window of the server, which then says nothing more
    reads: list[Callable[[], object]] = [lambda: next(stream), channel.receive]
    for read in reads:
        with pytest.raises(NalixError) as failure:
            read()
        assert failure.value.reason is nalix.ProtocolReason.TIMEOUT


@pytest.mark.parametrize("close", [False, True])
def test_a_session_that_its_callbacks_refer_to_is_collected(silent: Silent, close: bool) -> None:
    class Client:
        def __init__(self) -> None:
            self.session = Session(silent.url, on_reauthenticate=self.log_in, on_server_key_trusted=self.keep)
            self.session.on(Packet, self.keep)
            self.session.connect()

        def log_in(self, _: Session) -> None: ...

        def keep(self, _: object) -> None: ...

    client = Client()
    if close:
        client.session.close()
    gone = weakref.ref(client)
    gc.collect()
    assert gone() is client
    del client
    gc.collect()
    assert gone() is None


def test_lengths_of_time(silent: Silent) -> None:
    session = Session(silent.url, connect_timeout=math.inf, request_timeout=1e300, keep_alive_timeout=1e19)
    session.connect()
    channel = session.channel(0x0300)
    threading.Timer(0.2, session.disconnect).start()
    with pytest.raises(NalixError) as failure:
        session.request(Packet(0x0300), timeout=math.inf, deadline=math.inf)
    assert failure.value.code is StatusCode.CANCELLED
    with pytest.raises(NalixError):
        channel.receive(math.inf)
    for wrong in (-1.0, -math.inf, math.nan):
        with pytest.raises(ValueError):
            session.ping(wrong)
        with pytest.raises(ValueError):
            Session(silent.url, connect_timeout=wrong)


def test_no_keep_alive_interval_means_no_pings(silent: Silent) -> None:
    session = Session(silent.url, keep_alive_interval=0, keep_alive_timeout=0.001)
    session.connect()
    time.sleep(0.3)
    assert session.is_connected


@pytest.mark.skipif(not hasattr(os, "fork"), reason="needs fork")
@pytest.mark.filterwarnings("ignore:.*fork.*:DeprecationWarning")
def test_after_fork(silent: Silent) -> None:
    session = Session(silent.url)
    session.connect()
    channel = session.channel(0x0300)
    results: Any = multiprocessing.get_context("fork").SimpleQueue()

    def child() -> None:
        started = time.monotonic()
        refused = 0
        calls: list[Callable[[], object]] = [lambda: session.request(Packet(0x0300)), channel.receive]
        for call in calls:
            try:
                call()
            except RuntimeError:
                refused += 1
        session.close()
        results.put((refused, time.monotonic() - started < 1))

    process = multiprocessing.get_context("fork").Process(target=child)
    process.start()
    process.join(20)
    assert process.exitcode == 0 and results.get() == (2, True)
    assert session.is_connected


def test_filters_cannot_lock_up_the_connection(session: Session) -> None:
    uses: list[Callable[[], object]] = [
        lambda: session.is_connected,
        lambda: session.request(EchoPacket(b"2"), EchoPacket, timeout=1),
        lambda: session.send(EchoPacket(b"2")),
        session.close,
    ]
    for use in uses:

        def ask(_: EchoPacket) -> bool:
            use()
            return True

        with pytest.raises(RuntimeError, match="filter"):
            session.request(EchoPacket(b"1"), EchoPacket, matches=ask)

    # The collector may run in a filter as well.
    kept: list[object] = []

    def forget(_: EchoPacket) -> bool:
        kept.clear()
        return True

    kept += [session.channel(0x0300), session.stream(CountPacket(3), CountPacket)]
    assert session.request(EchoPacket(b"1"), EchoPacket, matches=forget)
    kept += [session.channel(0x0300), session.stream(CountPacket(3), CountPacket)]
    threading.Timer(0.1, session.send, (EchoPacket(b"pushed"),)).start()
    assert session.wait_for(EchoPacket, forget, timeout=5).data == b"pushed"
    assert session.ping() < 5


def test_waiting_for_a_push(session: Session) -> None:
    def send(*data: bytes) -> None:
        threading.Timer(0.1, lambda: [session.send(EchoPacket(each)) for each in data]).start()

    send(b"1", b"2", b"3")
    assert session.wait_for(EchoPacket, lambda e: e.data == b"2", timeout=5).data == b"2"
    send(b"1")
    with pytest.raises(NalixError) as failure:
        session.wait_for(EchoPacket, lambda e: e.data == b"2", timeout=0.3)
    assert failure.value.code is StatusCode.DEADLINE_EXCEEDED
    send(b"1")
    with pytest.raises(ZeroDivisionError):
        session.wait_for(EchoPacket, lambda _: 1 / 0 > 0, timeout=5)

    seen: list[EchoPacket] = []
    session.once(EchoPacket, seen.append)
    channel = session.channel(EchoPacket)
    send(b"1", b"2")
    assert [channel.receive(5).data, channel.receive(5).data] == [b"1", b"2"]
    session.ping()
    time.sleep(0.1)
    assert [each.data for each in seen] == [b"1"]


def test_the_interpreter_exits_while_filters_run(url: str) -> None:
    """Threads that stop there may hold locks that the last destructors need."""
    program = """
        import sys, threading, time
        import nalix
        from packets import EchoPacket

        session = nalix.Session(sys.argv[1])
        session.connect_with_resume()

        class Late:
            def __init__(self, *kept): self.kept = kept
            def __del__(self): self.kept = None

        sys.modules["late"] = Late(session.channel(0x0300), session.stream(EchoPacket(), 0x0300, is_end=bool))

        def slow(_):
            for _ in range(200_000): pass

        def wait(call):
            while True:
                try: call()
                except nalix.NalixError: pass

        session.on(EchoPacket, slow)
        for call in (lambda: session.wait_for(EchoPacket, slow, timeout=1),
                     lambda: session.request(EchoPacket(), EchoPacket, matches=slow, timeout=1)):
            threading.Thread(target=wait, args=(call,), daemon=True).start()
        time.sleep(0.2)
        for _ in range(200): session.send(EchoPacket())
        print("end")
    """
    for _ in range(3):
        arguments = [sys.executable, "-c", textwrap.dedent(program), url]
        done = subprocess.run(arguments, cwd=os.path.dirname(__file__), capture_output=True, text=True, timeout=30)
        assert (done.returncode, done.stdout, done.stderr) == (0, "end\n", "")
