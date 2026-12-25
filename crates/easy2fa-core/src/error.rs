use thiserror::Error;

/// Errors produced by the easy2fa core library.
#[derive(Debug, Error)]
pub enum Error {
    #[error("invalid base32 secret: {0}")]
    InvalidBase32(String),

    #[error("invalid otpauth URI: {0}")]
    InvalidUri(String),

    #[error("unsupported OTP type: {0}")]
    UnsupportedType(String),

    #[error("unsupported hash algorithm: {0}")]
    UnsupportedAlgorithm(String),

    #[error("invalid digits: {0} (expected 6..=8, or 5 for Steam)")]
    InvalidDigits(u32),

    #[error("invalid period: {0} (must be greater than zero)")]
    InvalidPeriod(u64),

    #[error("account not found: {0}")]
    AccountNotFound(String),

    #[error("wrong password or corrupted vault")]
    DecryptFailed,

    #[error("invalid vault file: {0}")]
    InvalidVault(String),

    #[error("cryptography error: {0}")]
    Crypto(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
