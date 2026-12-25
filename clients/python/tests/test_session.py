"""Without a host."""

import gc
import signal
import socket
import threading
import time
import weakref

import pytest

import nalix
from nalix import NalixError, Packet, Session, StatusCode


@pytest.fixture
def silent_url() -> str:
    """Of a server that accepts connections and never answers."""
    server = socket.create_server(("127.0.0.1", 0))
    threading.Thread(target=lambda: keep(server.accept()), daemon=True).start()
    return f"tcp://127.0.0.1:{server.getsockname()[1]}"


kept: list[object] = []
keep = kept.append


def test_failures_say_what_is_wrong() -> None:
    session = Session("tcp://127.0.0.1:1")
    with pytest.raises(NalixError) as failure:
        session.connect()
    assert failure.value.code is StatusCode.UNAVAILABLE
    with pytest.raises(NalixError, match="not connected"):
        session.send(Packet(1))
    with pytest.raises(TypeError, match="nalix.Packet"):
        session.send("hello")  # type: ignore[arg-type]
    with pytest.raises(TypeError, match="opcode"):
        session.request(Packet(1), str)  # type: ignore[arg-type]
    with pytest.raises(ValueError, match="-1"):
        Session("tcp://127.0.0.1:1", connect_timeout=-1)


def test_waiting_does_not_stop_other_threads(silent_url: str) -> None:
    session = Session(silent_url)
    session.connect()
    failures = []

    def request() -> None:
        with pytest.raises(NalixError) as failure:
            session.request(Packet(0x0200), timeout=30)
        failures.append(failure.value.code)

    waiting = [threading.Thread(target=request) for _ in range(8)]
    for thread in waiting:
        thread.start()
    time.sleep(0.1)
    session.disconnect()
    for thread in waiting:
        thread.join(5)
    assert failures == [StatusCode.CANCELLED] * 8


def test_events_and_their_end(silent_url: str) -> None:
    session = Session(silent_url)
    states: list[nalix.ConnectivityState] = []
    ended = threading.Event()
    session.on_state_change(states.append)  # stays although nobody keeps the subscription
    removed = session.on_state_change(lambda _: states.clear())
    removed.unsubscribe()
    removed.unsubscribe()
    reasons = []

    def on_disconnected(e: NalixError) -> None:
        reasons.append(e.code)
        ended.set()

    session.on_disconnected(on_disconnected)
    session.connect()
    session.disconnect()
    assert ended.wait(5)
    assert states == [nalix.ConnectivityState.CONNECTING, nalix.ConnectivityState.READY, nalix.ConnectivityState.SHUTDOWN]
    assert reasons == [StatusCode.CANCELLED]


def test_close_lets_go_of_the_callbacks(silent_url: str) -> None:
    class Listener:
        def __init__(self, session: Session) -> None:
            self.session = session

        def __call__(self, _: object) -> None: ...

    session = Session(silent_url)
    listener = Listener(session)
    gone = weakref.ref(listener)
    session.on(Packet, listener)
    session.connect()
    session.close()
    del session, listener
    gc.collect()
    assert gone() is None


@pytest.mark.skipif(not hasattr(signal, "pthread_kill"), reason="needs signals")
def test_ctrl_c_interrupts_a_channel(silent_url: str) -> None:
    session = Session(silent_url)
    session.connect()
    channel = session.channel(0x0300)
    assert channel.try_receive() is None
    with pytest.raises(NalixError) as failure:
        channel.receive(0.01)
    assert failure.value.code is StatusCode.DEADLINE_EXCEEDED

    main = threading.main_thread().ident
    assert main
    threading.Timer(0.2, signal.pthread_kill, (main, signal.SIGINT)).start()
    started = time.monotonic()
    with pytest.raises(KeyboardInterrupt):
        channel.receive()
    assert time.monotonic() - started < 3

    threading.Timer(0.1, channel.cancel).start()
    with pytest.raises(NalixError) as failure:
        next(channel)
    assert failure.value.code is StatusCode.CANCELLED
    session.close()
