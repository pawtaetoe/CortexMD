// A secret value or webhook secret in memory: wiped when dropped, never printed (docs/04 §5,
// Secret Handling).

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crypto_box::PublicKey;
use crypto_box::aead::OsRng;
use zeroize::Zeroizing;

use super::AdminError;

pub struct SecretText(Zeroizing<String>);

impl SecretText {
    // Takes the string over, so no other copy of it is left behind here.
    pub fn new(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }

    // Sealed for GitHub with the repository's (or environment's) public key, in base64, as
    // libsodium's `crypto_box_seal`; the plaintext is wiped as `self` drops here.
    pub(crate) fn seal(self, public_key: &str) -> Result<String, AdminError> {
        let key = STANDARD
            .decode(public_key.trim())
            .ok()
            .and_then(|bytes| <[u8; 32]>::try_from(bytes).ok())
            .ok_or_else(|| AdminError::Invalid("a public key that isn't 32 bytes".to_owned()))?;
        let sealed = PublicKey::from(key)
            .seal(&mut OsRng, self.expose().as_bytes())
            .map_err(|_| AdminError::Invalid("a public key that can't seal".to_owned()))?;
        drop(self);
        Ok(STANDARD.encode(sealed))
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretText(..)")
    }
}
