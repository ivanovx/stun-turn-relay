//! Hash used to derive the temporary password.

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::Sha256;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HmacAlgo {
    /// What coturn's `use-auth-secret` uses.
    Sha1,
    Sha256,
}

impl HmacAlgo {
    pub(super) fn tag(self, secret: &[u8], data: &[u8]) -> Vec<u8> {
        match self {
            HmacAlgo::Sha1 => {
                let mut mac =
                    Hmac::<Sha1>::new_from_slice(secret).expect("HMAC accepts any key length");
                mac.update(data);
                mac.finalize().into_bytes().to_vec()
            }
            HmacAlgo::Sha256 => {
                let mut mac =
                    Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts any key length");
                mac.update(data);
                mac.finalize().into_bytes().to_vec()
            }
        }
    }
}

impl FromStr for HmacAlgo {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "sha1" => Ok(HmacAlgo::Sha1),
            "sha256" => Ok(HmacAlgo::Sha256),
            other => Err(format!(
                "unknown algorithm {other:?} (expected sha1 or sha256)"
            )),
        }
    }
}
