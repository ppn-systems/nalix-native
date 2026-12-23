//! Wire enumerations. Matches Nalix.Abstractions.Networking.Protocols (Nalix 14.4.5).
//!
//! They are newtypes over the wire integer rather than Rust enums, so a value a newer host introduces is carried
//! through unchanged instead of being an error.

macro_rules! wire_enum {
    ($(#[$doc:meta])* $name:ident: $repr:ty { $($(#[$vdoc:meta])* $variant:ident = $value:expr,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub struct $name(pub $repr);

        impl $name {
            $($(#[$vdoc])* pub const $variant: Self = Self($value);)*

            /// The name of a known value.
            pub fn name(self) -> Option<&'static str> {
                match self {
                    $(Self::$variant => Some(stringify!($variant)),)*
                    _ => None,
                }
            }
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self.name() {
                    Some(name) => f.write_str(name),
                    None => write!(f, "{}({})", stringify!($name), self.0),
                }
            }
        }
    };
}
pub(crate) use wire_enum;

wire_enum! {
    /// Opcodes 0x0000..=0x00FF, reserved by the framework.
    ProtocolOpCode: u16 {
        SESSION_INIT = 0x0000,
        SYSTEM_CONTROL = 0x0001,
        SESSION_SIGNAL = 0x0002,
        SESSION_PROOF = 0x0003,
        SYSTEM_TIMESYNC = 0x0004,
        SESSION_TOFU = 0x0005,
        SESSION_CHALLENGE = 0x0006,
        SESSION_ESTABLISHED = 0x0007,
        SYSTEM_DIRECTIVE = 0x0008,
        SESSION_REKEY = 0x0009,
        POW_CHALLENGE = 0x000A,
        POW_PROOF = 0x000B,
        DATAGRAM_TICKET = 0x000C,
        TUNNEL_CHALLENGE = 0x00F1,
        TUNNEL_PROOF = 0x00F2,
        TUNNEL_REQUEST = 0x00F3,
        TUNNEL_PROVIDE_ACK = 0x00F4,
        TUNNEL_CONNECT_ACK = 0x00F5,
        TUNNEL_READY = 0x00F6,
        TUNNEL_PROVIDE = 0x00F7,
        TUNNEL_CONNECT = 0x00F8,
        TRAVERSAL_REFLECTOR_INIT = 0x00F9,
        TRAVERSAL_REFLECTOR_ALLOCATED = 0x00FA,
        TRAVERSAL_PEER_SIGNAL = 0x00FB,
        TRAVERSAL_NAT_PROBE_ACK = 0x00FC,
        TRAVERSAL_NAT_PROBE = 0x00FD,
        RUNTIME_OBSERVATION = 0x00FE,
        OBSERVABILITY_ACCESS = 0x00FF,
    }
}

wire_enum! {
    /// Subtypes of SYSTEM_CONTROL and SYSTEM_TIMESYNC frames.
    ControlType: u8 {
        NONE = 0x00,
        PING = 0x01,
        PONG = 0x02,
        DISCONNECT = 0x04,
        ERROR = 0x05,
        RESUME = 0x09,
        SHUTDOWN = 0x0A,
        REDIRECT = 0x0B,
        NOTICE = 0x0D,
        TIMEOUT = 0x10,
        FAIL = 0x11,
        TIMESYNCREQUEST = 0x12,
        TIMESYNCRESPONSE = 0x13,
        CIPHER_UPDATE = 0x14,
        CIPHER_UPDATE_ACK = 0x15,
        PUBLIC_KEY_REQUEST = 0x16,
        POW_REQUEST = 0x17,
        SESSION_REKEY = 0x18,
        SESSION_REKEY_ACK = 0x19,
        RESERVED1 = 0xFE,
        RESERVED2 = 0xFF,
    }
}

wire_enum! {
    /// Reason codes of control, directive and resume frames.
    ProtocolReason: u16 {
        NONE = 0,
        UNKNOWN = 1,
        CANCELLED = 2,
        NOT_IMPLEMENTED = 3,
        TEMPORARY_FAILURE = 4,
        DEPRECATED = 5,
        REQUEST_INVALID = 6,
        INTERNAL_ERROR = 7,
        TIMEOUT = 100,
        REMOTE_CLOSED = 101,
        LOCAL_CLOSED = 102,
        NETWORK_ERROR = 103,
        CONNECTION_REFUSED = 104,
        CONNECTION_RESET = 105,
        DNS_FAILURE = 106,
        MTU_VIOLATION = 107,
        CONGESTION = 108,
        KEEPALIVE_FAILED = 109,
        PROTOCOL_ERROR = 150,
        VERSION_UNSUPPORTED = 151,
        FRAME_TOO_LARGE = 152,
        MESSAGE_TOO_LARGE = 153,
        UNEXPECTED_MESSAGE = 154,
        MISSING_REQUIRED_FIELD = 155,
        DUPLICATE_MESSAGE = 156,
        STATE_VIOLATION = 157,
        CRYPTO_UNSUPPORTED = 158,
        COMPRESSION_UNSUPPORTED = 159,
        OPERATION_UNSUPPORTED = 160,
        MALFORMED_PACKET = 161,
        UNAUTHENTICATED = 200,
        UNAUTHORIZED = 201,
        FORBIDDEN = 202,
        ACCOUNT_LOCKED = 203,
        ACCOUNT_SUSPENDED = 204,
        BANNED = 205,
        IP_BLOCKED = 206,
        RATE_LIMITED = 207,
        TOKEN_EXPIRED = 208,
        TOKEN_REVOKED = 209,
        DEVICE_UNTRUSTED = 210,
        TLS_HANDSHAKE_FAILED = 260,
        TLS_REQUIRED = 261,
        TLS_CERT_INVALID = 262,
        SIGNATURE_INVALID = 263,
        CHECKSUM_FAILED = 264,
        DECRYPTION_FAILED = 265,
        REPLAY_DETECTED = 266,
        NONCE_INVALID = 267,
        POW_REQUIRED = 270,
        POW_INVALID = 271,
        SERVER_SHUTDOWN = 300,
        SERVICE_UNAVAILABLE = 301,
        MAINTENANCE = 302,
        OVERLOADED = 303,
        DEPENDENCY_FAILURE = 304,
        DATABASE_UNAVAILABLE = 305,
        CACHE_UNAVAILABLE = 306,
        QUEUE_UNAVAILABLE = 307,
        VALIDATION_FAILED = 350,
        NOT_FOUND = 351,
        ALREADY_EXISTS = 352,
        PRECONDITION_FAILED = 353,
        STATE_CONFLICT = 354,
        UNSUPPORTED_MEDIA_TYPE = 355,
        SERIALIZATION_FAILED = 356,
        UNSUPPORTED_PACKET = 357,
        TRANSFORM_FAILED = 358,
        THROTTLED = 400,
        SLOW_CONSUMER = 401,
        CREDIT_EXHAUSTED = 402,
        WINDOW_EXCEEDED = 403,
        RESOURCE_LIMIT = 450,
        MEMORY_EXHAUSTED = 451,
        CONNECTION_LIMIT = 452,
        FD_LIMIT = 453,
        DISK_FULL = 454,
        CPU_LIMIT = 455,
        CLIENT_QUIT = 500,
        ABORTED = 501,
        IDLE_TIMEOUT = 502,
        LOCAL_POLICY = 503,
        COMPRESSION_FAILED = 504,
        SESSION_NOT_FOUND = 550,
        SESSION_EXPIRED = 551,
        DUPLICATE_SESSION = 552,
        KEY_ROTATION_REQUIRED = 553,
        TIME_SKEW = 554,
        LEADER_CHANGE = 600,
        NOT_LEADER = 601,
        CONSENSUS_UNAVAILABLE = 602,
        STALE_READ = 603,
        REDIRECT = 650,
        MIGRATE = 651,
        REGION_UNAVAILABLE = 652,
        LEGAL_BLOCK = 700,
        CONTENT_VIOLATION = 701,
        AGE_RESTRICTED = 702,
        INVALID_USERNAME = 703,
        WEAK_PASSWORD = 704,
        RESERVED_900 = 900,
        RESERVED_901 = 901,
    }
}

wire_enum! {
    /// What a server recommends in a SYSTEM_DIRECTIVE.
    ProtocolAdvice: u8 {
        NONE = 0,
        RETRY = 1,
        BACKOFF_RETRY = 2,
        DO_NOT_RETRY = 3,
        REAUTHENTICATE = 4,
        SLOW_DOWN = 5,
        RECONNECT = 6,
        FIX_AND_RETRY = 7,
    }
}

wire_enum! {
    /// Bit flags of a SYSTEM_DIRECTIVE.
    ControlFlags: u8 {
        NONE = 0,
        IS_TRANSIENT = 1 << 0,
        IS_AUTHRELATED = 1 << 1,
        HAS_REDIRECT = 1 << 2,
        SLOW_DOWN = 1 << 3,
    }
}

impl ControlFlags {
    pub fn contains(self, flag: ControlFlags) -> bool {
        self.0 & flag.0 != 0
    }
}
