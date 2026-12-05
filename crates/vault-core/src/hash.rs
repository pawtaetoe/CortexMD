use std::fmt;

use sha2::{Digest, Sha256};

// SHA-256 of raw file bytes; the one hash used by rev_hash, sync, and blobs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RevHash(String);

impl RevHash {
    pub fn of(bytes: &[u8]) -> Self {
        let digest = Sha256::digest(bytes);
        let mut hex = String::with_capacity(64);
        for byte in digest.iter() {
            hex.push_str(&format!("{byte:02x}"));
        }
        Self(hex)
    }

    // A hash from outside, such as a client: exactly 64 lowercase hex digits, so it is safe
    // to use as a file name.
    pub fn parse(hex: &str) -> Option<Self> {
        let valid = hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        valid.then(|| Self(hex.to_owned()))
    }

    pub(crate) fn from_stored(hex: String) -> Self {
        Self(hex)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RevHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_digest() {
        assert_eq!(
            RevHash::of(b"abc").as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        );
    }

    #[test]
    fn parse_accepts_only_a_lowercase_sha256_hex_digest() {
        let hash = RevHash::of(b"abc");
        assert_eq!(RevHash::parse(hash.as_str()), Some(hash.clone()));
        for bad in [
            "",
            "../../etc/passwd",
            &hash.as_str().to_uppercase(),
            &hash.as_str()[..63],
            &format!("{}0", hash.as_str()),
            &format!("{}/", &hash.as_str()[..63]),
        ] {
            assert_eq!(RevHash::parse(bad), None, "{bad:?}");
        }
    }
}
