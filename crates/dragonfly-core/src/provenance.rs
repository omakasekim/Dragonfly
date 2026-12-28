//! Where a document came from.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Failure, Timestamp, as_text};

/// The SHA-256 of a content, in 64 small hexadecimal digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentHash([u8; 32]);

impl ContentHash {
    pub fn of(bytes: &[u8]) -> ContentHash {
        ContentHash(Sha256::digest(bytes).into())
    }

    /// Of everything that comes out of `from`, without holding it in memory. Also says how much it was.
    pub fn of_reader(mut from: impl std::io::Read) -> std::io::Result<(ContentHash, u64)> {
        let mut h = Sha256::new();
        let mut buf = vec![0; 1 << 16];
        let mut size = 0;
        loop {
            match from.read(&mut buf) {
                Ok(0) => return Ok((ContentHash(h.finalize().into()), size)),
                Ok(n) => {
                    h.update(&buf[..n]);
                    size += n as u64;
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl FromStr for ContentHash {
    type Err = Failure;
    fn from_str(s: &str) -> Result<ContentHash, Failure> {
        let bad = || Failure(format!("{:?} is no SHA-256 in hexadecimal digits", crate::number::short(s)));
        let digit = |b: u8| match b {
            b'0'..=b'9' => Ok(b - b'0'),
            b'a'..=b'f' => Ok(b - b'a' + 10),
            _ => Err(bad()),
        };
        let text: &[u8; 64] = s.as_bytes().try_into().map_err(|_| bad())?;
        let mut out = [0; 32];
        for (byte, pair) in out.iter_mut().zip(text.as_chunks::<2>().0) {
            *byte = digit(pair[0])? << 4 | digit(pair[1])?;
        }
        Ok(ContentHash(out))
    }
}

as_text!(ContentHash);

/// Where a stored document came from, when, and what may be done with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    /// A short name of the source, such as `ofac_sdn`.
    pub source: String,
    /// The address that was asked for, without anything secret in it.
    pub url: String,
    /// When this content was fetched, not when it was used again from the store.
    pub fetched_at: Timestamp,
    /// When the publisher says that it last changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<Timestamp>,
    pub sha256: ContentHash,
    pub bytes: u64,
    /// The licence with the attribution that it asks for.
    pub licence: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes() {
        let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(ContentHash::of(b"").to_string(), empty);
        assert_eq!(empty.parse(), Ok(ContentHash::of(b"")));
        assert_eq!(ContentHash::of_reader(&b"abc"[..]).unwrap(), (ContentHash::of(b"abc"), 3));
        for bad in ["", &empty[1..], &empty.to_uppercase(), &format!("{empty}0"), &empty.replace('e', "é")] {
            assert!(bad.parse::<ContentHash>().is_err(), "{bad}");
        }
    }
}
