//! Authenticated encryption for the vault (AES-256-GCM + Argon2id).

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm as Argon2Algorithm, Argon2, Params, Version};
use zeroize::Zeroizing;

use crate::error::{Error, Result};

const MAGIC: &[u8; 8] = b"EASY2FA\x01";
const FORMAT_VERSION: u32 = 1;
const KDF_ARGON2ID: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

/// Argon2id parameters stored in the vault header so devices with different
/// performance profiles can still open the same vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    /// Memory in KiB (default 64 MiB).
    pub memory_kib: u32,
    pub time_cost: u32,
    pub parallelism: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            memory_kib: 64 * 1024,
            time_cost: 3,
            parallelism: 1,
        }
    }
}

impl KdfParams {
    pub fn mobile() -> Self {
        Self {
            memory_kib: 32 * 1024,
            time_cost: 3,
            parallelism: 1,
        }
    }
}

fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|e| Error::Crypto(format!("RNG failed: {e}")))?;
    Ok(buf)
}

fn derive_key(
    password: &str,
    salt: &[u8; SALT_LEN],
    kdf: &KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>> {
    let params = Params::new(
        kdf.memory_kib,
        kdf.time_cost,
        kdf.parallelism,
        Some(KEY_LEN),
    )
    .map_err(|e| Error::Crypto(format!("invalid KDF parameters: {e}")))?;
    let argon2 = Argon2::new(Argon2Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon2
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|e| Error::Crypto(format!("key derivation failed: {e}")))?;
    Ok(key)
}

/// Encrypt plaintext into a self-describing binary vault file.
pub fn encrypt(plaintext: &[u8], password: &str, kdf: KdfParams) -> Result<Vec<u8>> {
    let salt = random_bytes::<SALT_LEN>()?;
    let nonce = random_bytes::<NONCE_LEN>()?;
    let key = derive_key(password, &salt, &kdf)?;

    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|e| Error::Crypto(e.to_string()))?;
    let mut header = Vec::with_capacity(8 + 4 + 1 + 4 + 4 + 4 + SALT_LEN + NONCE_LEN);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    header.push(KDF_ARGON2ID);
    header.extend_from_slice(&kdf.memory_kib.to_le_bytes());
    header.extend_from_slice(&kdf.time_cost.to_le_bytes());
    header.extend_from_slice(&kdf.parallelism.to_le_bytes());
    header.extend_from_slice(&salt);
    header.extend_from_slice(&nonce);

    let ciphertext = cipher
        .encrypt(
            &Nonce::from(nonce),
            Payload {
                msg: plaintext,
                aad: &header,
            },
        )
        .map_err(|e| Error::Crypto(format!("encryption failed: {e}")))?;

    header.extend_from_slice(&ciphertext);
    Ok(header)
}

/// Read the KDF parameters stored in a vault file header.
pub fn kdf_params(data: &[u8]) -> Result<KdfParams> {
    let header_len = 8 + 4 + 1 + 4 + 4 + 4 + SALT_LEN + NONCE_LEN;
    if data.len() < header_len + 16 {
        return Err(Error::InvalidVault("file is truncated".into()));
    }
    if &data[..8] != MAGIC {
        return Err(Error::InvalidVault("unrecognized vault magic".into()));
    }
    let version = u32::from_le_bytes(data[8..12].try_into().unwrap());
    if version != FORMAT_VERSION {
        return Err(Error::InvalidVault(format!(
            "unsupported format version {version}"
        )));
    }
    if data[12] != KDF_ARGON2ID {
        return Err(Error::InvalidVault(format!("unsupported KDF {}", data[12])));
    }
    Ok(KdfParams {
        memory_kib: u32::from_le_bytes(data[13..17].try_into().unwrap()),
        time_cost: u32::from_le_bytes(data[17..21].try_into().unwrap()),
        parallelism: u32::from_le_bytes(data[21..25].try_into().unwrap()),
    })
}

/// Decrypt a binary vault file produced by [`encrypt`].
pub fn decrypt(data: &[u8], password: &str) -> Result<Vec<u8>> {
    let header_len = 8 + 4 + 1 + 4 + 4 + 4 + SALT_LEN + NONCE_LEN;
    let kdf = kdf_params(data)?;
    let mut salt = [0u8; SALT_LEN];
    salt.copy_from_slice(&data[25..25 + SALT_LEN]);
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&data[25 + SALT_LEN..header_len]);

    let key = derive_key(password, &salt, &kdf)?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|e| Error::Crypto(e.to_string()))?;
    cipher
        .decrypt(
            &Nonce::from(nonce),
            Payload {
                msg: &data[header_len..],
                aad: &data[..header_len],
            },
        )
        .map_err(|_| Error::DecryptFailed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let fast = KdfParams {
            memory_kib: 32,
            time_cost: 1,
            parallelism: 1,
        };
        let data = encrypt(b"hello easy2fa", "correct horse battery staple", fast).unwrap();
        assert_eq!(
            decrypt(&data, "correct horse battery staple").unwrap(),
            b"hello easy2fa"
        );
        assert!(matches!(
            decrypt(&data, "wrong",),
            Err(Error::DecryptFailed)
        ));
    }

    #[test]
    fn detects_tampered_header_and_ciphertext() {
        let fast = KdfParams {
            memory_kib: 32,
            time_cost: 1,
            parallelism: 1,
        };
        let mut data = encrypt(b"secret payload", "pw", fast).unwrap();
        let last = data.len() - 1;
        data[last] ^= 0x01;
        assert!(matches!(decrypt(&data, "pw"), Err(Error::DecryptFailed)));
        data[0] = b'X';
        assert!(matches!(decrypt(&data, "pw"), Err(Error::InvalidVault(_))));
    }
}
