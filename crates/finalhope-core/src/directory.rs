//! Finding people by username over the internet, only for those who allow it.
//!
//! The record of a name is signed with a key made from the name alone, so
//! anyone who knows the name can replace it. What is found is a contact code
//! to check with its owner, never proof of who they are (ADR-0037).

use finalhope_internet::{Key, Records};
use finalhope_username::Username;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub fn seed(name: &Username) -> Zeroizing<[u8; 32]> {
    Zeroizing::new(
        Sha256::new()
            .chain_update(b"FINAL-HOPE username directory v1\0")
            .chain_update(name.as_str())
            .finalize()
            .into(),
    )
}

pub fn key(name: &Username) -> Key {
    Records::key(&seed(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_always_gives_the_same_key_and_another_name_another() {
        let name = |text| Username::parse(text).unwrap();
        assert_eq!(key(&name("Musafir")), key(&name("musafir")));
        assert_ne!(key(&name("musafir")), key(&name("musafir_2")));
    }
}
