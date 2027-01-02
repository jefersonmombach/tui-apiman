//! The random texts of a sign-in and the PKCE challenge (RFC 7636).

use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine as _};
use sha2::{Digest, Sha256};

use super::{AuthError, PkceMethod};

/// The number of random bytes that RFC 7636 recommends.
const RANDOM_BYTES: usize = 32;

/// 32 random bytes as 43 URL-safe characters. It is also the source of state values.
pub fn random_text() -> Result<String, AuthError> {
    let mut bytes = [0_u8; RANDOM_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| AuthError::Random)?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

/// The challenge of a verifier for the sign-in address.
pub fn challenge(method: PkceMethod, verifier: &str) -> String {
    match method {
        PkceMethod::S256 => BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)),
        PkceMethod::Plain => verifier.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_matches_the_example_of_rfc_7636() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            challenge(PkceMethod::S256, verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(challenge(PkceMethod::Plain, verifier), verifier);
    }

    #[test]
    fn a_random_text_is_url_safe_and_different_each_time() {
        let first = random_text().unwrap();
        assert_eq!(first.len(), 43);
        assert!(
            first
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
        );
        assert_ne!(first, random_text().unwrap());
    }
}
