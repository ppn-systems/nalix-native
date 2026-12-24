"""Client for Nalix hosts.

>>> import nalix
>>> with nalix.Session("wss://example.com/ws/") as session:
...     reply = session.request(nalix.Packet(0x0200, b"hello"))

`nalix.aio` has the same session for `asyncio`.
"""

from ._nalix import (
    NALIX_TARGET_VERSION,
    Packet,
    PacketChannel,
    PacketStream,
    Session,
    SessionState,
    Subscription,
    __version__,
)
from ._types import (
    CipherSuite,
    ConnectivityState,
    ConnectOutcome,
    ControlType,
    HandshakeResult,
    NalixError,
    ProtocolAdvice,
    ProtocolReason,
    StatusCode,
    TimeSyncResult,
)

__all__ = [
    "NALIX_TARGET_VERSION",
    "CipherSuite",
    "ConnectOutcome",
    "ConnectivityState",
    "ControlType",
    "HandshakeResult",
    "NalixError",
    "Packet",
    "PacketChannel",
    "PacketStream",
    "ProtocolAdvice",
    "ProtocolReason",
    "Session",
    "SessionState",
    "StatusCode",
    "Subscription",
    "TimeSyncResult",
    "__version__",
]
