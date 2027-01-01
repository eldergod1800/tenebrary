//! The recovery key: 32 random bytes the user writes down, as another way to
//! the master key when the password is forgotten. On paper it is 24 words,
//! encoded as in BIP 39 (the standard English list, 8 bits of checksum), so
//! a wrong or misplaced word is noticed. Unlike in BIP 39 nothing is derived
//! from the words: they are the bytes.

use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::error::{Error, Result};

/// In alphabetical order, so a word can be looked up by halving.
const LIST: &str = include_str!("recovery_words.txt");
pub const WORDS: usize = 24;

fn list() -> Vec<&'static str> {
    LIST.lines().collect()
}

/// A new key as 24 words with a space between. It opens nothing until
/// [`crate::Vault::set_recovery_key`].
pub fn new_words() -> Zeroizing<String> {
    let mut secret = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(&mut secret[..]);
    to_words(&secret)
}

fn to_words(secret: &[u8; 32]) -> Zeroizing<String> {
    let mut bytes = Zeroizing::new([0u8; 33]);
    bytes[..32].copy_from_slice(secret);
    bytes[32] = Sha256::digest(secret)[0];
    let list = list();
    // Room for the longest words, so nothing is left behind by growing.
    let mut out = Zeroizing::new(String::with_capacity(WORDS * 9));
    for i in 0..WORDS {
        let n = (0..11).fold(0usize, |n, b| {
            let bit = i * 11 + b;
            n << 1 | (bytes[bit / 8] >> (7 - bit % 8) & 1) as usize
        });
        if i > 0 {
            out.push(' ');
        }
        out.push_str(list[n]);
    }
    out
}

/// Reads the words as typed: capitals, numbers, commas and line breaks
/// don't matter. The error says what is wrong with them.
pub fn from_words(typed: &str) -> Result<Zeroizing<[u8; 32]>> {
    let typed = Zeroizing::new(typed.to_lowercase());
    let words: Vec<&str> = typed.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect();
    let list = list();
    let mut bytes = Zeroizing::new([0u8; 33]);
    for (i, w) in words.iter().take(WORDS).enumerate() {
        let n = list.binary_search(w).map_err(|_| Error::RecoveryWords(format!("Word {} isn't one a recovery key can have. Check its spelling.", i + 1)))?;
        for b in 0..11 {
            let bit = i * 11 + b;
            bytes[bit / 8] |= ((n >> (10 - b) & 1) as u8) << (7 - bit % 8);
        }
    }
    if words.len() != WORDS {
        return Err(Error::RecoveryWords(format!("A recovery key has {WORDS} words. You entered {}.", words.len())));
    }
    let mut secret = Zeroizing::new([0u8; 32]);
    secret.copy_from_slice(&bytes[..32]);
    if Sha256::digest(&secret[..])[0] != bytes[32] {
        return Err(Error::RecoveryWords("A word is wrong or in the wrong place. Compare them with what you wrote down.".into()));
    }
    Ok(secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_the_standard_one() {
        let sum = Sha256::digest(LIST.as_bytes());
        let hex: String = sum.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda");
        let l = list();
        assert!(l.len() == 2048 && l.is_sorted());
    }

    #[test]
    fn known_words() {
        // From BIP 39's own test vectors.
        let zero = "abandon ".repeat(23) + "art";
        assert_eq!(*to_words(&[0; 32]), zero);
        assert_eq!(*to_words(&[0xff; 32]), "zoo ".repeat(23) + "vote");
        assert_eq!(*to_words(&[0x80; 32]), "letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic bless");
        assert_eq!(*from_words(&zero).unwrap(), [0; 32]);
    }

    #[test]
    fn there_and_back_however_typed() {
        for _ in 0..50 {
            let w = new_words();
            let secret = from_words(&w).unwrap();
            assert_eq!(to_words(&secret), w);
            let numbered: String = w.split(' ').enumerate().map(|(i, x)| format!("{}. {},\n", i + 1, x.to_uppercase())).collect();
            assert_eq!(from_words(&numbered).unwrap(), secret);
        }
        assert_ne!(new_words(), new_words());
    }

    #[test]
    fn says_what_is_wrong() {
        let msg = |w: &str| from_words(w).unwrap_err().to_string();
        let good = "abandon ".repeat(23) + "art";
        assert!(msg("").contains("You entered 0"));
        assert!(msg(&good.replacen("abandon ", "", 1)).contains("You entered 23"));
        assert!(msg(&(good.clone() + " zoo")).contains("You entered 25"));
        assert!(msg(&good.replace("art", "arrt")).starts_with("Word 24 "));
        assert!(msg(&good.replace("art", "zoo")).contains("wrong place"));
        assert!(msg("art abandon").contains("You entered 2"));
    }
}
