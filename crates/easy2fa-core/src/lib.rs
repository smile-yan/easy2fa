//! # easy2fa-core
//!
//! Platform-independent 2FA engine shared by the `easy2fa` CLI and GUI apps:
//!
//! - RFC 4226 HOTP, RFC 6238 TOTP (SHA-1 / SHA-256 / SHA-512) and Steam Guard codes
//! - `otpauth://` provisioning URI parsing and generation
//! - AES-256-GCM encrypted vault with Argon2id key derivation
//! - Base32 helpers and plaintext backup import/export
//!
//! No OS-specific APIs are used, so this crate compiles on macOS, Linux, Windows,
//! Android, iOS and WebAssembly/WASI.

pub mod base32;
pub mod crypto;
pub mod error;
pub mod otp;
pub mod otpauth;
pub mod vault;

pub use error::{Error, Result};
pub use otp::{Algorithm, OtpCode, OtpConfig, OtpKind, Secret};
pub use otpauth::{ParsedOtp, build_uri, parse_uri, parse_uri_list};
pub use vault::{Account, Vault, now};

/// Default vault filename.
pub const DEFAULT_VAULT_FILE: &str = "easy2fa.vault";
