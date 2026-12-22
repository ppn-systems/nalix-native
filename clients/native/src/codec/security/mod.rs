pub mod aead;
pub mod envelope;
pub mod handshake_x25519;
pub mod proof_of_work;
pub mod session_resume_proof;

use hmac::{Hmac, Mac};
use sha3::Keccak256;

/// HMAC-Keccak256 over the concatenation of `parts`.
pub(crate) fn hmac_keccak256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut mac = Hmac::<Keccak256>::new_from_slice(key).expect("HMAC takes keys of any length");
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}
