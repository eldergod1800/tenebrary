//! Cryptography for pim.
//!
//! * Password → key: Argon2id.
//! * Symmetric encryption: XChaCha20-Poly1305 with random 192-bit nonces and
//!   caller-supplied associated data (AAD) that binds a ciphertext to its context.
//! * Key separation: HKDF-SHA-256 sub-keys derived from the vault master key.
//! * Public-key encryption: hybrid X25519 + ML-KEM-768 (FIPS 203). The two
//!   shared secrets are combined X-Wing style (SHA3-256 over both secrets, the
//!   X25519 ciphertext and public key, and a fixed label), so an attacker must
//!   break both algorithms. Used to hand the master key to a new device and,
//!   later, for sharing.
//!
//! Every secret type zeroizes itself on drop.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use ml_kem::{Decapsulate, Encapsulate, Kem, KeyExport, MlKem768, TryKeyInit};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use sha3::{Digest, Sha3_256};
use x25519_dalek::{PublicKey as XPublic, StaticSecret as XSecret};

/// A fresh X25519 secret from the OS RNG. Filled here rather than through
/// x25519-dalek's own RNG hook so the crate needs no rand_core of its own
/// (ml-kem and the rest of this module share one rand_core version).
/// Clamping happens inside the scalar multiplication.
fn x_random() -> XSecret {
    let mut b = zeroize::Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(b.as_mut());
    XSecret::from(*b)
}
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::{Error, Result};

/// Length in bytes of every symmetric key.
pub const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
/// Version byte in front of every sealed message, for future algorithm changes.
const SEAL_V1: u8 = 1;
const HKDF_SALT: &[u8] = b"pim/v1/hkdf";
/// X-Wing combiner label (draft-connolly-cfrg-xwing-kem).
const XWING_LABEL: &[u8] = b"\\.//^\\";

/// A 256-bit symmetric key. Zeroized on drop; never printed.
#[derive(Clone, Zeroize, ZeroizeOnDrop, PartialEq, Eq)]
pub struct Key([u8; KEY_LEN]);

impl Key {
    /// A fresh random key from the operating system's CSPRNG.
    pub fn random() -> Self {
        let mut k = [0u8; KEY_LEN];
        OsRng.fill_bytes(&mut k);
        Key(k)
    }
    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Key(bytes)
    }
    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }
    /// Derives an independent sub-key for one purpose (HKDF-SHA-256).
    /// Different `purpose` strings give unrelated keys.
    pub fn subkey(&self, purpose: &str) -> Key {
        let hk = Hkdf::<Sha256>::new(Some(HKDF_SALT), &self.0);
        let mut out = [0u8; KEY_LEN];
        hk.expand(purpose.as_bytes(), &mut out)
            .expect("32 bytes is a valid HKDF-SHA-256 output length");
        Key(out)
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(<redacted>)")
    }
}

/// What [`seal`] adds to the length: version, nonce and tag.
pub const SEAL_OVERHEAD: usize = 1 + NONCE_LEN + 16;

/// Encrypts `plaintext` with `key`. `aad` is authenticated but not encrypted;
/// the same `aad` must be given to [`open`].
///
/// Output: `version(1) ‖ nonce(24) ‖ ciphertext ‖ tag(16)`.
pub fn seal(key: &Key, aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    let ct = cipher
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: plaintext, aad })
        .expect("XChaCha20-Poly1305 encryption cannot fail for in-memory buffers");
    let mut out = Vec::with_capacity(1 + NONCE_LEN + ct.len());
    out.push(SEAL_V1);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    out
}

/// Decrypts a message produced by [`seal`]. Fails if the key or AAD is wrong
/// or the data was changed in any way.
pub fn open(key: &Key, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
    if sealed.len() < 1 + NONCE_LEN + 16 {
        return Err(Error::Decrypt);
    }
    if sealed[0] != SEAL_V1 {
        return Err(Error::UnsupportedVersion(sealed[0]));
    }
    let (nonce, ct) = sealed[1..].split_at(NONCE_LEN);
    let cipher = XChaCha20Poly1305::new(key.as_bytes().into());
    cipher
        .decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad })
        .map_err(|_| Error::Decrypt)
}

/// Argon2id settings, stored next to whatever they protect.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct KdfParams {
    /// Memory cost in KiB.
    pub m_kib: u32,
    /// Iterations.
    pub t: u32,
    /// Parallelism.
    pub p: u32,
    #[serde(with = "crate::hex::serde_bytes")]
    pub salt: Vec<u8>,
}

impl KdfParams {
    /// Defaults: 64 MiB, 3 passes, 1 lane. Phone-friendly, still strong.
    pub fn new_random() -> Self {
        let mut salt = vec![0u8; 16];
        OsRng.fill_bytes(&mut salt);
        KdfParams { m_kib: 64 * 1024, t: 3, p: 1, salt }
    }

    /// Cheap settings for unit tests only.
    #[cfg(any(test, feature = "insecure-test-kdf"))]
    pub fn insecure_for_tests() -> Self {
        KdfParams { m_kib: 64, t: 1, p: 1, salt: vec![7u8; 16] }
    }

    /// Refuses settings weaker than this app ever makes. For settings that
    /// come from a server: a dishonest one could ask for cheap ones, to
    /// guess the password from what it gets back.
    pub fn check_strong(&self) -> Result<()> {
        let min = KdfParams { m_kib: 64 * 1024, t: 3, p: 1, salt: Vec::new() };
        if self.m_kib < min.m_kib || self.t < min.t || !(16..=64).contains(&self.salt.len()) {
            return Err(Error::Kdf("the server asked for an unsafe sign-in, so nothing was sent to it".into()));
        }
        self.check_bounded()
    }

    /// Refuses settings far beyond what this app makes (64 MiB, 3 passes):
    /// a dishonest server could freeze or crash a phone with them.
    pub fn check_bounded(&self) -> Result<()> {
        if self.m_kib > 256 * 1024 || self.t > 10 || self.p > 4 {
            return Err(Error::Kdf("the server asked for too much memory or time".into()));
        }
        Ok(())
    }

    pub fn derive(&self, password: &[u8]) -> Result<Key> {
        // Settings can come from elsewhere: don't let them eat all memory or never finish.
        if self.m_kib > 1 << 20 || self.t > 64 || self.p > 16 {
            return Err(Error::Kdf("the settings ask for too much memory or time".into()));
        }
        let params = Params::new(self.m_kib, self.t, self.p, Some(KEY_LEN))
            .map_err(|e| Error::Kdf(e.to_string()))?;
        let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let mut out = [0u8; KEY_LEN];
        argon
            .hash_password_into(password, &self.salt, &mut out)
            .map_err(|e| Error::Kdf(e.to_string()))?;
        Ok(Key(out))
    }
}

/// A hash that recognizes these exact bytes again (not secret, not keyed).
pub fn fingerprint(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// The key a device signs in to a sync server with, from the vault password
/// under the server account's own Argon2id settings (a different salt from
/// the vault's). The server stores only a hash of it; it is neither the
/// password nor any key that decrypts data.
pub fn server_auth_key(password: &str, kdf: &KdfParams) -> Result<[u8; KEY_LEN]> {
    let k = kdf.derive(crate::password::normalize(password).as_bytes())?;
    Ok(*k.subkey("pim/v1/server-auth").as_bytes())
}

/// The master key encrypted under a password-derived key.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WrappedKey {
    pub kdf: KdfParams,
    #[serde(with = "crate::hex::serde_bytes")]
    pub sealed: Vec<u8>,
}

const WRAP_AAD: &[u8] = b"pim/v1/wrapped-master-key";

impl WrappedKey {
    pub fn wrap(master: &Key, password: &[u8], kdf: KdfParams) -> Result<Self> {
        let kek = kdf.derive(password)?;
        Ok(WrappedKey { sealed: seal(&kek, WRAP_AAD, master.as_bytes()), kdf })
    }

    /// Returns [`Error::Decrypt`] for a wrong password.
    pub fn unwrap(&self, password: &[u8]) -> Result<Key> {
        let kek = self.kdf.derive(password)?;
        let mut bytes = open(&kek, WRAP_AAD, &self.sealed)?;
        let key: [u8; KEY_LEN] = bytes.as_slice().try_into().map_err(|_| Error::Decrypt)?;
        bytes.zeroize();
        Ok(Key(key))
    }
}

// ---------------------------------------------------------------------------
// Hybrid post-quantum public-key encryption
// ---------------------------------------------------------------------------

type MlDk = ml_kem::DecapsulationKey768;
type MlEk = ml_kem::EncapsulationKey768;

/// A device's hybrid public key (X25519 + ML-KEM-768). Safe to publish.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HybridPublicKey {
    #[serde(with = "crate::hex::serde_bytes")]
    pub x25519: Vec<u8>,
    #[serde(with = "crate::hex::serde_bytes")]
    pub mlkem768: Vec<u8>,
}

/// A device's hybrid secret key.
pub struct HybridSecretKey {
    x: XSecret,
    m: MlDk,
}

impl HybridSecretKey {
    pub fn generate() -> (HybridSecretKey, HybridPublicKey) {
        let x = x_random();
        let (m, ek) = MlKem768::generate_keypair();
        let public = HybridPublicKey {
            x25519: XPublic::from(&x).as_bytes().to_vec(),
            mlkem768: ek.to_bytes().to_vec(),
        };
        (HybridSecretKey { x, m }, public)
    }

    pub fn public(&self) -> HybridPublicKey {
        HybridPublicKey {
            x25519: XPublic::from(&self.x).as_bytes().to_vec(),
            mlkem768: self.m.encapsulation_key().to_bytes().to_vec(),
        }
    }
}

/// Output of encapsulation: what the sender transmits.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HybridCiphertext {
    #[serde(with = "crate::hex::serde_bytes")]
    pub x25519_ephemeral: Vec<u8>,
    #[serde(with = "crate::hex::serde_bytes")]
    pub mlkem768: Vec<u8>,
}

fn combine(ss_m: &[u8], ss_x: &[u8], ct_x: &[u8], pk_x: &[u8]) -> Key {
    let mut h = Sha3_256::new();
    h.update(ss_m);
    h.update(ss_x);
    h.update(ct_x);
    h.update(pk_x);
    h.update(XWING_LABEL);
    Key(h.finalize().into())
}

fn x_pub(bytes: &[u8]) -> Result<XPublic> {
    let arr: [u8; 32] = bytes.try_into().map_err(|_| Error::InvalidKey)?;
    Ok(XPublic::from(arr))
}

/// Creates a fresh shared secret for `pk`. Returns what to send and the secret.
pub fn encapsulate(pk: &HybridPublicKey) -> Result<(HybridCiphertext, Key)> {
    let pk_x = x_pub(&pk.x25519)?;
    let ek = MlEk::new_from_slice(&pk.mlkem768).map_err(|_| Error::InvalidKey)?;

    let eph = x_random();
    let ct_x = XPublic::from(&eph);
    let ss_x = eph.diffie_hellman(&pk_x);
    if !ss_x.was_contributory() {
        return Err(Error::InvalidKey);
    }
    let (ct_m, ss_m) = ek.encapsulate();

    let key = combine(ss_m.as_slice(), ss_x.as_bytes(), ct_x.as_bytes(), pk_x.as_bytes());
    Ok((
        HybridCiphertext { x25519_ephemeral: ct_x.as_bytes().to_vec(), mlkem768: ct_m.to_vec() },
        key,
    ))
}

/// Recovers the shared secret from a [`HybridCiphertext`].
pub fn decapsulate(sk: &HybridSecretKey, ct: &HybridCiphertext) -> Result<Key> {
    let ct_x = x_pub(&ct.x25519_ephemeral)?;
    let ss_x = sk.x.diffie_hellman(&ct_x);
    if !ss_x.was_contributory() {
        return Err(Error::InvalidKey);
    }
    let ss_m = sk.m.decapsulate_slice(&ct.mlkem768).map_err(|_| Error::InvalidKey)?;
    let pk_x = XPublic::from(&sk.x);
    Ok(combine(ss_m.as_slice(), ss_x.as_bytes(), ct_x.as_bytes(), pk_x.as_bytes()))
}

/// A message encrypted to a hybrid public key.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SealedToKey {
    pub kem: HybridCiphertext,
    #[serde(with = "crate::hex::serde_bytes")]
    pub sealed: Vec<u8>,
}

/// Encrypts `plaintext` so only the holder of `pk`'s secret key can read it.
pub fn seal_to(pk: &HybridPublicKey, aad: &[u8], plaintext: &[u8]) -> Result<SealedToKey> {
    let (kem, key) = encapsulate(pk)?;
    Ok(SealedToKey { sealed: seal(&key, aad, plaintext), kem })
}

pub fn open_from(sk: &HybridSecretKey, aad: &[u8], msg: &SealedToKey) -> Result<Vec<u8>> {
    let key = decapsulate(sk, &msg.kem)?;
    open(&key, aad, &msg.sealed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_roundtrip() {
        let k = Key::random();
        let ct = seal(&k, b"ctx", b"hello");
        assert_eq!(open(&k, b"ctx", &ct).unwrap(), b"hello");
    }

    #[test]
    fn nonces_are_unique() {
        let k = Key::random();
        assert_ne!(seal(&k, b"", b"same"), seal(&k, b"", b"same"));
    }

    #[test]
    fn wrong_key_aad_or_tamper_fails() {
        let k = Key::random();
        let mut ct = seal(&k, b"item-1", b"secret");
        assert!(open(&Key::random(), b"item-1", &ct).is_err());
        assert!(open(&k, b"item-2", &ct).is_err(), "AAD must bind context");
        let last = ct.len() - 1;
        ct[last] ^= 1;
        assert!(open(&k, b"item-1", &ct).is_err());
        assert!(open(&k, b"", &[1, 2, 3]).is_err());
    }

    #[test]
    fn subkeys_are_independent_and_stable() {
        let mk = Key::random();
        assert_ne!(mk.subkey("a"), mk.subkey("b"));
        assert_eq!(mk.subkey("a"), mk.subkey("a"));
        assert_ne!(&mk, &mk.subkey("a"));
    }

    #[test]
    fn wrapped_master_key() {
        let mk = Key::random();
        let w = WrappedKey::wrap(&mk, b"correct horse", KdfParams::insecure_for_tests()).unwrap();
        assert_eq!(w.unwrap(b"correct horse").unwrap(), mk);
        assert!(matches!(w.unwrap(b"wrong"), Err(Error::Decrypt)));
        // survives JSON round trip
        let j = serde_json::to_string(&w).unwrap();
        let w2: WrappedKey = serde_json::from_str(&j).unwrap();
        assert_eq!(w2.unwrap(b"correct horse").unwrap(), mk);
    }

    #[test]
    fn hybrid_kem_agrees() {
        let (sk, pk) = HybridSecretKey::generate();
        assert_eq!(sk.public(), pk);
        let (ct, k1) = encapsulate(&pk).unwrap();
        let k2 = decapsulate(&sk, &ct).unwrap();
        assert_eq!(k1, k2);
        // a second encapsulation gives a different key
        let (_, k3) = encapsulate(&pk).unwrap();
        assert_ne!(k1, k3);
    }

    #[test]
    fn hybrid_needs_both_halves() {
        let (sk, pk) = HybridSecretKey::generate();
        let (ct, k1) = encapsulate(&pk).unwrap();
        // Corrupt the ML-KEM half. ML-KEM uses implicit rejection, so this gives
        // an unrelated key rather than an error.
        let mut bad_m = ct.clone();
        bad_m.mlkem768[0] ^= 1;
        assert_ne!(decapsulate(&sk, &bad_m).unwrap(), k1);
        // Swap in a different X25519 ephemeral key: also an unrelated key.
        let (other, _) = encapsulate(&pk).unwrap();
        let mut bad_x = ct.clone();
        bad_x.x25519_ephemeral = other.x25519_ephemeral;
        assert_ne!(decapsulate(&sk, &bad_x).unwrap(), k1);
    }

    #[test]
    fn seal_to_device() {
        let (sk, pk) = HybridSecretKey::generate();
        let (other, _) = HybridSecretKey::generate();
        let msg = seal_to(&pk, b"enroll", b"master key bytes").unwrap();
        assert_eq!(open_from(&sk, b"enroll", &msg).unwrap(), b"master key bytes");
        assert!(open_from(&other, b"enroll", &msg).is_err());
        assert!(open_from(&sk, b"other", &msg).is_err());
    }
}
