//! RFC 4648 Base32 encoding/decoding, tolerant of whitespace, dashes and padding.

use crate::error::{Error, Result};

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn decode_symbol(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a'),
        b'2'..=b'7' => Some(byte - b'2' + 26),
        _ => None,
    }
}

/// Encode arbitrary bytes into uppercase Base32 without padding.
pub fn encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(5) * 8);
    let mut buffer: u32 = 0;
    let mut bits = 0usize;

    for &byte in data {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ALPHABET[((buffer >> bits) & 0x1f) as usize]));
        }
    }
    if bits > 0 {
        out.push(char::from(
            ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize],
        ));
    }
    out
}

/// Decode a Base32 string, ignoring whitespace, hyphens and `=` padding.
pub fn decode(input: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 5 / 8);
    let mut buffer: u32 = 0;
    let mut bits = 0usize;

    for byte in input.bytes() {
        if byte.is_ascii_whitespace() || byte == b'-' || byte == b'=' {
            continue;
        }
        let value = decode_symbol(byte).ok_or_else(|| {
            Error::InvalidBase32(format!("unexpected character '{}'", byte as char))
        })?;
        buffer = (buffer << 5) | u32::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }

    // Any leftover bits must be zero padding.
    if bits >= 5 || (buffer & ((1 << bits) - 1)) != 0 {
        return Err(Error::InvalidBase32("invalid padding bits".into()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4648_vectors() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"f"), "MY======".trim_end_matches('='));
        assert_eq!(encode(b"fo"), "MZXQ====".trim_end_matches('='));
        assert_eq!(encode(b"foo"), "MZXW6===".trim_end_matches('='));
        assert_eq!(encode(b"foob"), "MZXW6YQ=".trim_end_matches('='));
        assert_eq!(encode(b"fooba"), "MZXW6YTB".trim_end_matches('='));
        assert_eq!(encode(b"foobar"), "MZXW6YTBOI");

        for (plain, coded) in [
            ("", ""),
            ("f", "MY"),
            ("fo", "MZXQ"),
            ("foo", "MZXW6"),
            ("foob", "MZXW6YQ"),
            ("fooba", "MZXW6YTB"),
            ("foobar", "MZXW6YTBOI"),
        ] {
            assert_eq!(decode(coded).unwrap(), plain.as_bytes());
            assert_eq!(decode(&format!("{coded}====")).unwrap(), plain.as_bytes());
        }
    }

    #[test]
    fn tolerant_of_case_and_separators() {
        assert_eq!(
            decode("jbsw y3dp ehpk 3pxp\n").unwrap(),
            b"Hello!\xde\xad\xbe\xef"
        );
        assert_eq!(
            decode("jbsw-y3dp-ehpk-3pxp").unwrap(),
            b"Hello!\xde\xad\xbe\xef"
        );
    }

    #[test]
    fn rejects_invalid_characters_and_padding() {
        assert!(decode("MZXW6!!!").is_err());
        assert!(decode("MZ").is_err()); // non-zero padding bits
        assert_eq!(decode("MY").unwrap(), b"f");
    }
}
