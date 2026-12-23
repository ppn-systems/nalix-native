use crate::abstractions::status::{NalixError, Result, StatusCode};

/// Random bytes from the operating system's cryptographic generator. Fails rather than fall back to a weaker one.
pub fn secure_random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes)
        .map_err(|e| NalixError::new(StatusCode::Internal, format!("No secure random source: {e}")))?;
    Ok(bytes)
}
