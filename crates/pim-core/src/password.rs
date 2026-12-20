//! Password rules shared by every app, so a password set on one device always
//! works on another.

use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use crate::{Error, Result};

/// Fewest characters a new password may have.
pub const MIN_CHARS: usize = 8;
/// Most characters a new password may have. Far beyond what adds security
/// (the key is 256 bits), but a fixed, documented limit means no app or text
/// field ever silently cuts a password short (Qt's default cap is 32,767).
pub const MAX_CHARS: usize = 1024;

/// Checks the length of a new password (in characters, not bytes).
pub fn check_new(password: &str) -> Result<()> {
    let n = password.chars().count();
    if n < MIN_CHARS {
        Err(Error::PasswordTooShort(MIN_CHARS))
    } else if n > MAX_CHARS {
        Err(Error::PasswordTooLong(MAX_CHARS))
    } else {
        Ok(())
    }
}

/// Unicode NFC form. "ö" can arrive as one code point or as "o" + a combining
/// mark depending on the keyboard, OS or the app it was pasted from; both
/// must give the same key on every device.
pub fn normalize(password: &str) -> Zeroizing<String> {
    Zeroizing::new(password.nfc().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composed_and_decomposed_are_equal() {
        let composed = "p\u{00e4}ssw\u{00f6}rd"; // ä, ö as single code points
        let decomposed = "pa\u{0308}sswo\u{0308}rd"; // a/o + combining diaeresis
        assert_ne!(composed, decomposed);
        assert_eq!(*normalize(composed), *normalize(decomposed));
    }

    #[test]
    fn length_limits_count_characters() {
        assert!(matches!(check_new("1234567"), Err(Error::PasswordTooShort(8))));
        assert!(check_new("12345678").is_ok());
        assert!(check_new(&"\u{00f6}".repeat(MAX_CHARS)).is_ok()); // 2 bytes each, still 1024 chars
        assert!(matches!(check_new(&"x".repeat(MAX_CHARS + 1)), Err(Error::PasswordTooLong(1024))));
    }
}
