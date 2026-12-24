use crate::abstractions::security::CipherSuiteType;
use crate::codec::security::handshake_x25519::Key;
use crate::environment::sequencing::SequenceCounter;

/// Connection state of a session. The numbers are part of the C ABI.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectivityState {
    Idle = 0,
    Connecting = 1,
    /// The transport is open.
    Ready = 2,
    /// The connection failed or was lost.
    TransientFailure = 3,
    /// Disconnected on request.
    Shutdown = 4,
}

/// The cryptographic state of a session. Counterpart of Nalix.SDK.Transport.SessionState.
///
/// The sequence counters live next to the key they belong to: a resumed session continues them, a new key restarts
/// them. For the same reason, never let two live sessions use copies of one state.
#[derive(Clone)]
pub struct SessionState {
    pub(crate) secret: Option<Key>,
    pub(crate) session_token: u64,
    pub(crate) encryption_enabled: bool,
    pub(crate) suite: CipherSuiteType,
    /// The server has not acknowledged `suite` yet. A resume proves the key only, so afterwards the two sides might use
    /// different ciphers.
    pub(crate) suite_unconfirmed: bool,
    pub(crate) trusted_server_key: Option<[u8; 32]>,
    pub(crate) send_sequence: SequenceCounter,
    pub(crate) receive_sequence: SequenceCounter,
    /// The key before the last rekey and its replay window: replies the server encrypted before it read the rekey are
    /// still on their way. Only for receiving, and only until the first frame under the new key.
    pub(crate) previous: Option<(Key, SequenceCounter)>,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            secret: None,
            session_token: 0,
            encryption_enabled: false,
            suite: CipherSuiteType::CHACHA20_POLY1305,
            suite_unconfirmed: false,
            trusted_server_key: None,
            send_sequence: SequenceCounter::default(),
            receive_sequence: SequenceCounter::default(),
            previous: None,
        }
    }
}

impl SessionState {
    pub fn is_encrypted(&self) -> bool {
        self.encryption_enabled
    }

    pub fn session_token(&self) -> u64 {
        self.session_token
    }

    pub fn suite(&self) -> CipherSuiteType {
        self.suite
    }

    /// The server key trusted on first use, once its handshake succeeded.
    pub fn trusted_server_key(&self) -> Option<&[u8; 32]> {
        self.trusted_server_key.as_ref()
    }

    /// Whether there is a token and a key to resume with, and no doubt about the cipher.
    pub fn can_resume(&self) -> bool {
        self.session_token != 0 && self.secret.is_some() && !self.suite_unconfirmed
    }

    /// Installs a freshly negotiated key. Encryption starts with [`activate`](Self::activate).
    pub(crate) fn install_key(&mut self, key: Key) {
        *self = Self { secret: Some(key), trusted_server_key: self.trusted_server_key, ..Self::default() };
    }

    /// The server confirmed the key and issued `session_token`.
    pub(crate) fn activate(&mut self, session_token: u64) {
        self.session_token = session_token;
        self.encryption_enabled = true;
    }

    /// Replaces the key of a live session.
    pub(crate) fn rotate_key(&mut self, key: Key) {
        let received = std::mem::take(&mut self.receive_sequence);
        self.previous = self.secret.replace(key).map(|old| (old, received));
        self.send_sequence.reset();
    }

    /// Forgets the session but not the trusted server key, or the next handshake would trust any server.
    pub(crate) fn clear(&mut self) {
        *self = Self { trusted_server_key: self.trusted_server_key, ..Self::default() };
    }
}
