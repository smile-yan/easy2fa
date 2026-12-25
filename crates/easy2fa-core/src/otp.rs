//! RFC 4226 (HOTP), RFC 6238 (TOTP) and Steam Guard OTP generation.

use std::fmt;

use hmac::{Hmac, Mac};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use zeroize::{Zeroize, Zeroizing};

use crate::base32;
use crate::error::{Error, Result};

/// Steam Guard uses its own 26-character alphabet.
pub const STEAM_ALPHABET: &[u8; 26] = b"23456789BCDFGHJKMNPQRTVWXY";

/// Hash algorithm used for HMAC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Algorithm {
    #[default]
    Sha1,
    Sha256,
    Sha512,
}

impl Algorithm {
    pub fn parse(value: &str) -> Result<Self> {
        match value.to_ascii_uppercase().as_str() {
            "SHA1" => Ok(Self::Sha1),
            "SHA256" => Ok(Self::Sha256),
            "SHA512" => Ok(Self::Sha512),
            other => Err(Error::UnsupportedAlgorithm(other.to_owned())),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sha1 => "SHA1",
            Self::Sha256 => "SHA256",
            Self::Sha512 => "SHA512",
        }
    }
}

/// OTP variant and its time/counter parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum OtpKind {
    Totp { period: u64 },
    Hotp { counter: u64 },
    Steam { period: u64 },
}

impl OtpKind {
    pub fn period(self) -> Option<u64> {
        match self {
            Self::Totp { period } | Self::Steam { period } => Some(period),
            Self::Hotp { .. } => None,
        }
    }
}

/// A secret key that zeroizes its memory when dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    pub fn from_base32(input: &str) -> Result<Self> {
        Ok(Self(Zeroizing::new(base32::decode(input)?)))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn to_base32(&self) -> String {
        base32::encode(&self.0)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl Serialize for Secret {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_base32())
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let encoded = String::deserialize(deserializer)?;
        Secret::from_base32(&encoded).map_err(serde::de::Error::custom)
    }
}

/// Everything needed to generate a one-time password for an account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtpConfig {
    pub secret: Secret,
    #[serde(default)]
    pub algorithm: Algorithm,
    pub digits: u32,
    pub kind: OtpKind,
}

/// A freshly generated OTP together with its validity window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtpCode {
    pub value: String,
    /// Seconds until the next code; `None` for counter-based HOTP.
    pub remaining: Option<u64>,
    /// The time step used (or HOTP counter).
    pub counter: u64,
}

impl OtpConfig {
    pub fn new(secret: Secret, algorithm: Algorithm, digits: u32, kind: OtpKind) -> Result<Self> {
        let steam_five = matches!(kind, OtpKind::Steam { .. }) && digits == 5;
        if !(6..=8).contains(&digits) && !steam_five {
            return Err(Error::InvalidDigits(digits));
        }
        match kind {
            OtpKind::Totp { period } | OtpKind::Steam { period } if period == 0 => {
                return Err(Error::InvalidPeriod(period));
            }
            _ => {}
        }
        Ok(Self {
            secret,
            algorithm,
            digits,
            kind,
        })
    }

    /// Generate the code for a given Unix timestamp (seconds).
    pub fn code(&self, unix_time: u64) -> Result<OtpCode> {
        match self.kind {
            OtpKind::Totp { period } => {
                let counter = unix_time / period;
                let value = self.code_for_counter(counter)?;
                Ok(OtpCode {
                    value,
                    remaining: Some(period - unix_time % period),
                    counter,
                })
            }
            OtpKind::Hotp { counter } => Ok(OtpCode {
                value: self.code_for_counter(counter)?,
                remaining: None,
                counter,
            }),
            OtpKind::Steam { period } => {
                let counter = unix_time / period;
                let value = steam_code(self.secret.as_bytes(), counter)?;
                Ok(OtpCode {
                    value,
                    remaining: Some(period - unix_time % period),
                    counter,
                })
            }
        }
    }

    /// Generate the RFC 4226 code for an explicit counter value.
    pub fn code_for_counter(&self, counter: u64) -> Result<String> {
        let digest = hmac_digest(
            self.algorithm,
            self.secret.as_bytes(),
            &counter.to_be_bytes(),
        )?;
        let offset = (digest[digest.len() - 1] & 0x0f) as usize;
        let binary = ((u32::from(digest[offset]) & 0x7f) << 24)
            | (u32::from(digest[offset + 1]) << 16)
            | (u32::from(digest[offset + 2]) << 8)
            | u32::from(digest[offset + 3]);
        let modulus = 10u32.pow(self.digits);
        Ok(format!(
            "{:0width$}",
            binary % modulus,
            width = self.digits as usize
        ))
    }

    /// Seconds remaining in the current time window (`None` for HOTP).
    pub fn remaining_seconds(&self, unix_time: u64) -> Option<u64> {
        self.kind.period().map(|period| period - unix_time % period)
    }
}

fn hmac_digest(algorithm: Algorithm, secret: &[u8], message: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    macro_rules! compute {
        ($hash:ty) => {{
            let mut mac =
                Hmac::<$hash>::new_from_slice(secret).map_err(|e| Error::Crypto(e.to_string()))?;
            mac.update(message);
            Zeroizing::new(mac.finalize().into_bytes().to_vec())
        }};
    }
    Ok(match algorithm {
        Algorithm::Sha1 => compute!(Sha1),
        Algorithm::Sha256 => compute!(Sha256),
        Algorithm::Sha512 => compute!(Sha512),
    })
}

/// Generate a 5-character Steam Guard code for the given 30-second step.
pub fn steam_code(secret: &[u8], counter: u64) -> Result<String> {
    let digest = hmac_digest(Algorithm::Sha1, secret, &counter.to_be_bytes())?;
    let offset = (digest[digest.len() - 1] & 0x0f) as usize;
    let mut code = ((u32::from(digest[offset]) & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);

    let mut out = String::with_capacity(5);
    for _ in 0..5 {
        let idx = (code % 26) as usize;
        out.push(char::from(STEAM_ALPHABET[idx]));
        code /= 26;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RFC_SECRET: &[u8] = b"12345678901234567890";

    fn rfc_config(digits: u32, algorithm: Algorithm) -> OtpConfig {
        OtpConfig::new(
            Secret::from_bytes(RFC_SECRET.to_vec()),
            algorithm,
            digits,
            OtpKind::Totp { period: 30 },
        )
        .unwrap()
    }

    #[test]
    fn rfc4226_hotp_vectors() {
        let cfg = OtpConfig::new(
            Secret::from_bytes(RFC_SECRET.to_vec()),
            Algorithm::Sha1,
            6,
            OtpKind::Hotp { counter: 0 },
        )
        .unwrap();
        let expected = [
            "755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583",
            "399871", "520489",
        ];
        for (counter, code) in expected.iter().enumerate() {
            assert_eq!(&cfg.code_for_counter(counter as u64).unwrap(), code);
        }
    }

    #[test]
    fn rfc6238_totp_sha1_vectors() {
        let cfg = rfc_config(8, Algorithm::Sha1);
        let vectors = [
            (59, "94287082"),
            (1111111109, "07081804"),
            (1111111111, "14050471"),
            (1234567890, "89005924"),
            (2000000000, "69279037"),
            (20000000000, "65353130"),
        ];
        for (time, code) in vectors {
            assert_eq!(cfg.code(time).unwrap().value, code, "at t={time}");
        }
    }

    #[test]
    fn rfc6238_totp_sha256_and_sha512() {
        let cfg = |secret: &[u8], algorithm| {
            OtpConfig::new(
                Secret::from_bytes(secret.to_vec()),
                algorithm,
                8,
                OtpKind::Totp { period: 30 },
            )
            .unwrap()
        };
        let sha256 = cfg(b"12345678901234567890123456789012", Algorithm::Sha256);
        assert_eq!(sha256.code(1111111109).unwrap().value, "68084774");
        let sha512 = cfg(
            b"1234567890123456789012345678901234567890123456789012345678901234",
            Algorithm::Sha512,
        );
        assert_eq!(sha512.code(1111111109).unwrap().value, "25091201");
    }

    #[test]
    fn steam_code_format_and_determinism() {
        let secret = Secret::from_base32("JBSWY3DPEHPK3PXP").unwrap();
        let a = steam_code(secret.as_bytes(), 1234567890 / 30).unwrap();
        let b = steam_code(secret.as_bytes(), 1234567890 / 30).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 5);
        assert!(a.bytes().all(|c| STEAM_ALPHABET.contains(&c)));
    }

    #[test]
    fn secret_roundtrip_and_debug_hides_value() {
        let secret = Secret::from_base32("JBSWY3DPEHPK3PXP").unwrap();
        assert_eq!(secret.to_base32(), "JBSWY3DPEHPK3PXP");
        assert_eq!(format!("{secret:?}"), "Secret(***)");
        assert_eq!(
            serde_json::from_str::<Secret>(&serde_json::to_string(&secret).unwrap()).unwrap(),
            secret
        );
    }

    #[test]
    fn validation() {
        assert!(
            OtpConfig::new(
                Secret::from_bytes(vec![]),
                Algorithm::Sha1,
                5,
                OtpKind::Totp { period: 30 }
            )
            .is_err()
        );
        assert!(
            OtpConfig::new(
                Secret::from_bytes(vec![]),
                Algorithm::Sha1,
                6,
                OtpKind::Totp { period: 0 }
            )
            .is_err()
        );
    }
}
