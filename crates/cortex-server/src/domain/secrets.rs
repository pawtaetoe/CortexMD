// Bearer tokens and pairing codes: made from the OS random source, stored only as SHA-256
// hashes, and checked in constant time.

use std::fmt::Write as _;
use std::io;

use subtle::ConstantTimeEq;
use vault_core::RevHash;

// 256-bit token secrets (docs/02 §1, Device Tokens).
const SECRET_BYTES: usize = 32;
// Public lookup half of a token, so the secret half is only ever compared, never queried.
const SELECTOR_BYTES: usize = 8;
// Crockford base32: no I, L, O or U, so a code read aloud or retyped can't be misread.
const CODE_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
// 10 symbols, 50 bits; with the /pair rate limit and 10-minute life, out of guessing range.
const CODE_LEN: usize = 10;

// Which table a token belongs to; a token of one kind never matches the other's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Device,
    Agent,
}

impl TokenKind {
    fn prefix(self) -> &'static str {
        match self {
            Self::Device => "cxd",
            Self::Agent => "cxa",
        }
    }
}

// A token as issued: `<prefix>_<selector>_<secret>`. Only `selector` and the secret's hash
// are stored.
pub struct IssuedToken {
    pub selector: String,
    pub secret_hash: String,
    pub token: String,
}

impl IssuedToken {
    pub fn new(kind: TokenKind) -> io::Result<Self> {
        let selector = random_hex(SELECTOR_BYTES)?;
        let secret = random_hex(SECRET_BYTES)?;
        Ok(Self {
            token: format!("{}_{selector}_{secret}", kind.prefix()),
            secret_hash: hash(&secret),
            selector,
        })
    }
}

// A presented bearer token, split; `None` if it isn't one of `kind`'s shape.
pub struct PresentedToken<'a> {
    pub selector: &'a str,
    secret: &'a str,
}

impl<'a> PresentedToken<'a> {
    pub fn parse(kind: TokenKind, token: &'a str) -> Option<Self> {
        let rest = token.strip_prefix(kind.prefix())?.strip_prefix('_')?;
        let (selector, secret) = rest.split_once('_')?;
        let valid = selector.len() == SELECTOR_BYTES * 2
            && secret.len() == SECRET_BYTES * 2
            && is_hex(selector)
            && is_hex(secret);
        valid.then_some(Self { selector, secret })
    }

    // Whether the secret hashes to `stored`, compared in constant time.
    pub fn matches(&self, stored: &str) -> bool {
        hash(self.secret).as_bytes().ct_eq(stored.as_bytes()).into()
    }
}

// A one-time pairing code for people to type, shown as `XXXXX-XXXXX`.
pub fn new_pairing_code() -> io::Result<String> {
    let mut bytes = [0_u8; CODE_LEN];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    // 256 is a multiple of 32, so taking each byte mod 32 has no bias.
    let symbols: String = bytes
        .iter()
        .map(|byte| CODE_ALPHABET[usize::from(*byte) % CODE_ALPHABET.len()] as char)
        .collect();
    Ok(format!("{}-{}", &symbols[..5], &symbols[5..]))
}

// A typed code as stored: dashes and spaces dropped, upper case.
pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|char| !matches!(char, '-' | ' '))
        .map(|char| char.to_ascii_uppercase())
        .collect()
}

pub fn hash(secret: &str) -> String {
    RevHash::of(secret.as_bytes()).as_str().to_owned()
}

pub fn random_bytes(bytes: usize) -> io::Result<Vec<u8>> {
    let mut buffer = vec![0_u8; bytes];
    getrandom::fill(&mut buffer).map_err(io::Error::other)?;
    Ok(buffer)
}

pub fn random_hex(bytes: usize) -> io::Result<String> {
    let buffer = random_bytes(bytes)?;
    let mut hex = String::with_capacity(bytes * 2);
    for byte in buffer {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

fn is_hex(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_issued_token_matches_only_its_own_hash() {
        let issued = IssuedToken::new(TokenKind::Device).unwrap();
        let presented = PresentedToken::parse(TokenKind::Device, &issued.token).unwrap();
        assert_eq!(presented.selector, issued.selector);
        assert!(presented.matches(&issued.secret_hash));
        let other = IssuedToken::new(TokenKind::Device).unwrap();
        assert!(!presented.matches(&other.secret_hash));
        assert_eq!(issued.token.len(), 3 + 1 + 16 + 1 + 64);
    }

    #[test]
    fn a_token_of_one_kind_does_not_parse_as_the_other() {
        let agent = IssuedToken::new(TokenKind::Agent).unwrap();
        assert!(PresentedToken::parse(TokenKind::Device, &agent.token).is_none());
        assert!(PresentedToken::parse(TokenKind::Agent, &agent.token).is_some());
    }

    #[test]
    fn malformed_tokens_do_not_parse() {
        let good = IssuedToken::new(TokenKind::Device).unwrap().token;
        for bad in [
            "",
            "cxd",
            "cxd_",
            &good[..good.len() - 1],
            &format!("{good}0"),
            &good.to_uppercase().replacen("CXD", "cxd", 1),
            &good.replacen('_', "-", 2),
        ] {
            assert!(
                PresentedToken::parse(TokenKind::Device, bad).is_none(),
                "{bad}"
            );
        }
    }

    #[test]
    fn pairing_codes_use_the_unambiguous_alphabet_and_normalize() {
        let code = new_pairing_code().unwrap();
        assert_eq!(code.len(), 11);
        assert_eq!(&code[5..6], "-");
        let typed = normalize_code(&code.to_lowercase().replace('-', " "));
        assert_eq!(typed.len(), CODE_LEN);
        assert!(typed.bytes().all(|byte| CODE_ALPHABET.contains(&byte)));
        assert_eq!(typed, normalize_code(&code));
    }
}
