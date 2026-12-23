use super::networking::protocols::wire_enum;

wire_enum! {
    /// Cipher suites. Matches Nalix.Abstractions.Security.CipherSuiteType; sessions use the two authenticated ones.
    CipherSuiteType: u8 {
        NONE = 0,
        SALSA20 = 3,
        CHACHA20 = 4,
        SALSA20_POLY1305 = 7,
        CHACHA20_POLY1305 = 8,
    }
}
