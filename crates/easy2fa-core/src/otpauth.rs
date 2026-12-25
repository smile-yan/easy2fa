//! `otpauth://` URI parsing and generation (Google Authenticator Key URI format).

use crate::error::{Error, Result};
use crate::otp::{Algorithm, OtpConfig, OtpKind, Secret};

/// An account decoded from an `otpauth://` URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedOtp {
    pub issuer: Option<String>,
    pub label: String,
    pub config: OtpConfig,
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push(hi << 4 | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &byte in input.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Parse an `otpauth://totp/...` or `otpauth://hotp/...` URI.
pub fn parse_uri(uri: &str) -> Result<ParsedOtp> {
    let uri = uri.trim();
    let rest = uri
        .strip_prefix("otpauth://")
        .or_else(|| uri.strip_prefix("steam://"))
        .ok_or_else(|| Error::InvalidUri("expected otpauth:// or steam:// scheme".into()))?;

    let (authority_and_path, query) = match rest.split_once('?') {
        Some((a, q)) => (a, q),
        None => (rest, ""),
    };
    let (kind_str, path) = authority_and_path
        .split_once('/')
        .ok_or_else(|| Error::InvalidUri("missing OTP type or label".into()))?;

    let kind_str = kind_str.to_ascii_lowercase();
    let mut params = std::collections::HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        params.insert(
            percent_decode(key).to_ascii_lowercase(),
            percent_decode(value),
        );
    }

    let secret_str = params
        .get("secret")
        .ok_or_else(|| Error::InvalidUri("missing secret parameter".into()))?;
    let secret = Secret::from_base32(secret_str)?;
    if secret.as_bytes().is_empty() {
        return Err(Error::InvalidUri("empty secret".into()));
    }

    let label_and_issuer = percent_decode(path.trim_start_matches('/'));
    let (path_issuer, label) = match label_and_issuer.split_once(':') {
        Some((issuer, label)) => (Some(issuer.trim().to_owned()), label.trim().to_owned()),
        None => (None, label_and_issuer.trim().to_owned()),
    };
    let issuer = params
        .get("issuer")
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or(path_issuer);
    let label = if label.is_empty() {
        issuer.clone().unwrap_or_else(|| "Untitled".to_owned())
    } else {
        label
    };
    let issuer_hint = issuer.as_deref().unwrap_or("");

    let algorithm = match params.get("algorithm") {
        Some(value) => Algorithm::parse(value)?,
        None => Algorithm::Sha1,
    };

    let default_digits = if kind_str == "steam" || issuer_hint.eq_ignore_ascii_case("steam") {
        5
    } else {
        6
    };
    let digits = match params.get("digits") {
        Some(value) => value
            .parse::<u32>()
            .map_err(|_| Error::InvalidUri(format!("invalid digits: {value}")))?,
        None => default_digits,
    };

    let period = match params.get("period") {
        Some(value) => value
            .parse::<u64>()
            .map_err(|_| Error::InvalidUri(format!("invalid period: {value}")))?,
        None => 30,
    };

    let kind = match kind_str.as_str() {
        "hotp" => {
            let counter = match params.get("counter") {
                Some(value) => value
                    .parse::<u64>()
                    .map_err(|_| Error::InvalidUri(format!("invalid counter: {value}")))?,
                None => 0,
            };
            OtpKind::Hotp { counter }
        }
        "totp" | "steam" => {
            if kind_str == "steam" || issuer_hint.eq_ignore_ascii_case("steam") {
                OtpKind::Steam { period }
            } else {
                OtpKind::Totp { period }
            }
        }
        other => return Err(Error::UnsupportedType(other.to_owned())),
    };

    let config = OtpConfig::new(secret, algorithm, digits, kind)?;
    Ok(ParsedOtp {
        issuer,
        label,
        config,
    })
}

/// Build an `otpauth://` URI from an issuer, label and OTP configuration.
pub fn build_uri(issuer: &str, label: &str, config: &OtpConfig) -> Result<String> {
    let host = match config.kind {
        OtpKind::Totp { .. } => "totp",
        OtpKind::Hotp { .. } => "hotp",
        OtpKind::Steam { .. } => "totp",
    };
    let path = if issuer.is_empty() {
        percent_encode(label)
    } else {
        format!("{}:{}", percent_encode(issuer), percent_encode(label))
    };
    let mut query = format!("secret={}", config.secret.to_base32());
    if !issuer.is_empty() {
        query.push_str(&format!("&issuer={}", percent_encode(issuer)));
    }
    if config.algorithm != Algorithm::Sha1 {
        query.push_str(&format!("&algorithm={}", config.algorithm.as_str()));
    }
    if !matches!(config.kind, OtpKind::Steam { .. }) {
        query.push_str(&format!("&digits={}", config.digits));
    }
    match config.kind {
        OtpKind::Totp { period } | OtpKind::Steam { period } => {
            if period != 30 {
                query.push_str(&format!("&period={period}"));
            }
        }
        OtpKind::Hotp { counter } => query.push_str(&format!("&counter={counter}")),
    }
    Ok(format!("otpauth://{host}/{path}?{query}"))
}

/// Parse multiple `otpauth://` URIs, one per line, ignoring blank lines and `#` comments.
pub fn parse_uri_list(input: &str) -> Result<Vec<ParsedOtp>> {
    let mut result = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        result.push(parse_uri(trimmed)?);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_standard_uri() {
        let uri = "otpauth://totp/Google:alice%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=Google&algorithm=SHA256&digits=8&period=60";
        let parsed = parse_uri(uri).unwrap();
        assert_eq!(parsed.issuer.as_deref(), Some("Google"));
        assert_eq!(parsed.label, "alice@example.com");
        assert_eq!(parsed.config.algorithm, Algorithm::Sha256);
        assert_eq!(parsed.config.digits, 8);
        assert_eq!(parsed.config.kind, OtpKind::Totp { period: 60 });
        assert_eq!(parsed.config.secret.to_base32(), "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn parse_hotp_and_steam() {
        let hotp =
            parse_uri("otpauth://hotp/Example:bob?secret=JBSWY3DPEHPK3PXP&counter=7").unwrap();
        assert_eq!(hotp.config.kind, OtpKind::Hotp { counter: 7 });
        assert_eq!(hotp.config.digits, 6);

        let steam =
            parse_uri("otpauth://totp/Steam:player?secret=JBSWY3DPEHPK3PXP&issuer=Steam").unwrap();
        assert_eq!(steam.config.kind, OtpKind::Steam { period: 30 });
        assert_eq!(steam.config.digits, 5);
    }

    #[test]
    fn uri_roundtrip() {
        let parsed = parse_uri(
            "otpauth://totp/GitHub:octocat?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&digits=8&period=45&algorithm=SHA512",
        )
        .unwrap();
        let rebuilt = build_uri(
            parsed.issuer.as_deref().unwrap(),
            &parsed.label,
            &parsed.config,
        )
        .unwrap();
        assert_eq!(parse_uri(&rebuilt).unwrap(), parsed);
    }

    #[test]
    fn rejects_bad_uris() {
        assert!(parse_uri("https://example.com").is_err());
        assert!(parse_uri("otpauth://totp/Foo?issuer=Foo").is_err());
        assert!(parse_uri("otpauth://totp/Foo?secret=NOT_BASE32!!!").is_err());
        assert!(parse_uri("otpauth://totp/Foo?secret=JBSWY3DPEHPK3PXP&digits=9").is_err());
    }

    #[test]
    fn parse_list_skips_comments() {
        let list = "# backup\n\notpauth://totp/A:1?secret=JBSWY3DPEHPK3PXP\n";
        assert_eq!(parse_uri_list(list).unwrap().len(), 1);
    }
}
