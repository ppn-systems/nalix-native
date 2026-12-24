"""The enums, results and the error of the client. `tests/test_types.py` compares the numbers with the Rust client."""

from __future__ import annotations

from enum import IntEnum
from typing import NamedTuple


class StatusCode(IntEnum):
    """What kind of failure it was, the codes of gRPC."""

    OK = 0
    CANCELLED = 1
    UNKNOWN = 2
    INVALID_ARGUMENT = 3
    DEADLINE_EXCEEDED = 4
    NOT_FOUND = 5
    ALREADY_EXISTS = 6
    PERMISSION_DENIED = 7
    RESOURCE_EXHAUSTED = 8
    FAILED_PRECONDITION = 9
    ABORTED = 10
    OUT_OF_RANGE = 11
    UNIMPLEMENTED = 12
    INTERNAL = 13
    UNAVAILABLE = 14
    DATA_LOSS = 15
    UNAUTHENTICATED = 16


class ConnectivityState(IntEnum):
    IDLE = 0
    CONNECTING = 1
    READY = 2
    """The transport is open."""
    TRANSIENT_FAILURE = 3
    """The connection failed or was lost."""
    SHUTDOWN = 4
    """Disconnected on request."""


class _Wire(IntEnum):
    """A number from the wire. One that this version has no name for is kept, as UNKNOWN_<number>."""

    @classmethod
    def _missing_(cls, value: object) -> _Wire | None:
        if not isinstance(value, int) or value < 0:
            return None
        member = int.__new__(cls, value)
        member._name_ = f"UNKNOWN_{value}"
        member._value_ = value
        return member


class ControlType(_Wire):
    """Subtypes of SYSTEM_CONTROL frames."""

    NONE = 0x00
    PING = 0x01
    PONG = 0x02
    DISCONNECT = 0x04
    ERROR = 0x05
    RESUME = 0x09
    SHUTDOWN = 0x0A
    REDIRECT = 0x0B
    NOTICE = 0x0D
    TIMEOUT = 0x10
    FAIL = 0x11
    TIMESYNCREQUEST = 0x12
    TIMESYNCRESPONSE = 0x13
    CIPHER_UPDATE = 0x14
    CIPHER_UPDATE_ACK = 0x15
    PUBLIC_KEY_REQUEST = 0x16
    POW_REQUEST = 0x17
    SESSION_REKEY = 0x18
    SESSION_REKEY_ACK = 0x19
    RESERVED1 = 0xFE
    RESERVED2 = 0xFF


class ProtocolReason(_Wire):
    """Why something was refused or ended."""

    NONE = 0
    UNKNOWN = 1
    CANCELLED = 2
    NOT_IMPLEMENTED = 3
    TEMPORARY_FAILURE = 4
    DEPRECATED = 5
    REQUEST_INVALID = 6
    INTERNAL_ERROR = 7
    TIMEOUT = 100
    REMOTE_CLOSED = 101
    LOCAL_CLOSED = 102
    NETWORK_ERROR = 103
    CONNECTION_REFUSED = 104
    CONNECTION_RESET = 105
    DNS_FAILURE = 106
    MTU_VIOLATION = 107
    CONGESTION = 108
    KEEPALIVE_FAILED = 109
    PROTOCOL_ERROR = 150
    VERSION_UNSUPPORTED = 151
    FRAME_TOO_LARGE = 152
    MESSAGE_TOO_LARGE = 153
    UNEXPECTED_MESSAGE = 154
    MISSING_REQUIRED_FIELD = 155
    DUPLICATE_MESSAGE = 156
    STATE_VIOLATION = 157
    CRYPTO_UNSUPPORTED = 158
    COMPRESSION_UNSUPPORTED = 159
    OPERATION_UNSUPPORTED = 160
    MALFORMED_PACKET = 161
    UNAUTHENTICATED = 200
    UNAUTHORIZED = 201
    FORBIDDEN = 202
    ACCOUNT_LOCKED = 203
    ACCOUNT_SUSPENDED = 204
    BANNED = 205
    IP_BLOCKED = 206
    RATE_LIMITED = 207
    TOKEN_EXPIRED = 208
    TOKEN_REVOKED = 209
    DEVICE_UNTRUSTED = 210
    TLS_HANDSHAKE_FAILED = 260
    TLS_REQUIRED = 261
    TLS_CERT_INVALID = 262
    SIGNATURE_INVALID = 263
    CHECKSUM_FAILED = 264
    DECRYPTION_FAILED = 265
    REPLAY_DETECTED = 266
    NONCE_INVALID = 267
    POW_REQUIRED = 270
    POW_INVALID = 271
    SERVER_SHUTDOWN = 300
    SERVICE_UNAVAILABLE = 301
    MAINTENANCE = 302
    OVERLOADED = 303
    DEPENDENCY_FAILURE = 304
    DATABASE_UNAVAILABLE = 305
    CACHE_UNAVAILABLE = 306
    QUEUE_UNAVAILABLE = 307
    VALIDATION_FAILED = 350
    NOT_FOUND = 351
    ALREADY_EXISTS = 352
    PRECONDITION_FAILED = 353
    STATE_CONFLICT = 354
    UNSUPPORTED_MEDIA_TYPE = 355
    SERIALIZATION_FAILED = 356
    UNSUPPORTED_PACKET = 357
    TRANSFORM_FAILED = 358
    THROTTLED = 400
    SLOW_CONSUMER = 401
    CREDIT_EXHAUSTED = 402
    WINDOW_EXCEEDED = 403
    RESOURCE_LIMIT = 450
    MEMORY_EXHAUSTED = 451
    CONNECTION_LIMIT = 452
    FD_LIMIT = 453
    DISK_FULL = 454
    CPU_LIMIT = 455
    CLIENT_QUIT = 500
    ABORTED = 501
    IDLE_TIMEOUT = 502
    LOCAL_POLICY = 503
    COMPRESSION_FAILED = 504
    SESSION_NOT_FOUND = 550
    SESSION_EXPIRED = 551
    DUPLICATE_SESSION = 552
    KEY_ROTATION_REQUIRED = 553
    TIME_SKEW = 554
    LEADER_CHANGE = 600
    NOT_LEADER = 601
    CONSENSUS_UNAVAILABLE = 602
    STALE_READ = 603
    REDIRECT = 650
    MIGRATE = 651
    REGION_UNAVAILABLE = 652
    LEGAL_BLOCK = 700
    CONTENT_VIOLATION = 701
    AGE_RESTRICTED = 702
    INVALID_USERNAME = 703
    WEAK_PASSWORD = 704
    RESERVED_900 = 900
    RESERVED_901 = 901


class ProtocolAdvice(_Wire):
    """What a server recommends after it rejected a request."""

    NONE = 0
    RETRY = 1
    BACKOFF_RETRY = 2
    DO_NOT_RETRY = 3
    REAUTHENTICATE = 4
    SLOW_DOWN = 5
    RECONNECT = 6
    FIX_AND_RETRY = 7


class CipherSuite(_Wire):
    """Sessions use the two with POLY1305."""

    NONE = 0
    SALSA20 = 3
    CHACHA20 = 4
    SALSA20_POLY1305 = 7
    CHACHA20_POLY1305 = 8


class ConnectOutcome(NamedTuple):
    resumed: bool
    """False when a full handshake was needed."""
    reason: ProtocolReason
    """Why the session was not resumed."""


class HandshakeResult(NamedTuple):
    session_token: int
    server_public_key: bytes
    """The server's static key, verified by the handshake."""


class TimeSyncResult(NamedTuple):
    round_trip: float
    offset: float
    """How far the server clock is ahead of the local one, in seconds."""


class NalixError(Exception):
    """The failure of a Nalix operation."""

    def __init__(
        self,
        code: int,
        message: str,
        reason: int = 0,
        advice: int | None = None,
        transient: bool = False,
        retry_after: float = 0.0,
        credit: int = 0,
        close_code: int | None = None,
    ) -> None:
        super().__init__(code, message, reason, advice, transient, retry_after, credit, close_code)
        self.code = StatusCode(code)
        self.message = message
        self.reason = ProtocolReason(reason)
        self.advice = None if advice is None else ProtocolAdvice(advice)
        """Set when the server rejected a request."""
        self.transient = transient
        self.retry_after = retry_after
        """Seconds the server asked to wait before a retry; 0 when it gave no hint."""
        self.credit = credit
        """Request credit the server reported as left."""
        self.close_code = close_code
        """WebSocket close code when the connection was closed."""

    def __str__(self) -> str:
        reason = f" ({self.reason.name})" if self.reason else ""
        return f"{self.code.name}{reason}: {self.message}"
