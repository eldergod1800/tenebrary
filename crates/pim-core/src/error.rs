use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("decryption failed (wrong password or key, or the data was changed)")]
    Decrypt,
    #[error("unsupported format version {0}")]
    UnsupportedVersion(u8),
    #[error("invalid key")]
    InvalidKey,
    #[error("key derivation failed: {0}")]
    Kdf(String),
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("vault already exists at {0}")]
    VaultExists(String),
    #[error("no vault at {0}")]
    NoVault(String),
    #[error("item not found")]
    NotFound,
    /// A file chosen for import isn't what it should be (wrong app, damaged).
    #[error("{0}")]
    BadFile(String),
    /// What's wrong with the words of a recovery key.
    #[error("{0}")]
    RecoveryWords(String),
    #[error("This file is encrypted. Enter its password.")]
    NeedsPassword,
    #[error("Use at least {0} characters.")]
    PasswordTooShort(usize),
    #[error("Passwords can be at most {0} characters.")]
    PasswordTooLong(usize),
}

pub type Result<T> = std::result::Result<T, Error>;
