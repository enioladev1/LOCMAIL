//! Cryptographically secure randomness, sourced from the operating system.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// The operating system random source is unavailable. There is no safe
/// fallback, so callers must abort the operation.
#[derive(Debug, thiserror::Error)]
#[error("operating system random source unavailable: {0}")]
pub struct RandomError(#[from] getrandom::Error);

/// Returns `N` random bytes.
pub fn bytes<const N: usize>() -> Result<[u8; N], RandomError> {
    let mut buffer = [0_u8; N];
    getrandom::fill(&mut buffer)?;
    Ok(buffer)
}

/// Returns a URL-safe token carrying 256 bits of entropy.
pub fn token() -> Result<String, RandomError> {
    Ok(URL_SAFE_NO_PAD.encode(bytes::<32>()?))
}

/// Returns `length` characters drawn uniformly from `alphabet`.
///
/// Uses rejection sampling so that no character is favoured when the alphabet
/// length does not divide 256.
///
/// # Panics
///
/// Never panics for a non-empty ASCII alphabet of at most 256 symbols; those
/// bounds are checked in debug builds.
pub fn string(alphabet: &[u8], length: usize) -> Result<String, RandomError> {
    debug_assert!(!alphabet.is_empty() && alphabet.len() <= 256 && alphabet.is_ascii());
    let size = alphabet.len().max(1);
    // Largest multiple of `size` that fits in the byte range.
    let limit = 256 - (256 % size);
    let mut out = String::with_capacity(length);
    while out.len() < length {
        for byte in bytes::<64>()? {
            let value = usize::from(byte);
            if value < limit
                && let Some(symbol) = alphabet.get(value % size)
            {
                out.push(char::from(*symbol));
                if out.len() == length {
                    break;
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_respects_length_and_alphabet() {
        let value = string(b"abc", 500).unwrap();
        assert_eq!(value.len(), 500);
        assert!(value.chars().all(|c| "abc".contains(c)));
    }

    #[test]
    fn tokens_are_unique() {
        assert_ne!(token().unwrap(), token().unwrap());
        assert_eq!(token().unwrap().len(), 43);
    }
}
