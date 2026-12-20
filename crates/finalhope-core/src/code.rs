//! The code that people send each other to become contacts over the internet.
//! It holds the public key and a check against typing mistakes.

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use finalhope_identity::{PUBLIC_KEY_LENGTH, PublicKey};
use sha2::{Digest, Sha256};

const START: &str = "FH.";
const CHECK_BYTES: usize = 3;
const CODE_CHARS: usize = (PUBLIC_KEY_LENGTH + CHECK_BYTES).div_ceil(3) * 4 - 1;

fn check(key: &[u8]) -> [u8; CHECK_BYTES] {
    let hash = Sha256::new()
        .chain_update(b"FINAL-HOPE contact code v1\0")
        .chain_update(key)
        .finalize();
    [hash[0], hash[1], hash[2]]
}

pub fn write(key: &PublicKey) -> String {
    let bytes = [key.as_bytes().as_slice(), &check(key.as_bytes())].concat();
    format!("{START}{}", BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

/// Finds a code in a text, because people copy whole messages.
pub fn read(text: &str) -> Option<PublicKey> {
    text.match_indices(START).find_map(|(at, _)| {
        let code = text.get(at + START.len()..)?.get(..CODE_CHARS)?;
        let bytes = BASE64_URL_SAFE_NO_PAD.decode(code).ok()?;
        let (key, found) = bytes.split_at_checked(PUBLIC_KEY_LENGTH)?;
        (found == check(key)).then(|| PublicKey::from_bytes(key))?
    })
}

#[cfg(test)]
mod tests {
    use finalhope_identity::Identity;

    use super::*;

    #[test]
    fn codes_survive_a_message_but_not_a_mistake() {
        for seed in 0..50 {
            let key = Identity::from_seed(&[seed; 32]).public_key();
            let code = write(&key);
            assert_eq!(code.len(), START.len() + CODE_CHARS);
            assert_eq!(read(&code), Some(key));
            assert_eq!(read(&format!("Add me: FH. or {code}, thanks")), Some(key));
            let wrong = code.replacen(
                &code[10..11],
                if &code[10..11] == "A" { "B" } else { "A" },
                1,
            );
            assert_eq!(read(&wrong), None);
            assert_eq!(read(&code[..code.len() - 1]), None);
        }
        assert_eq!(read("FH.\u{e9}\u{e9}"), None);
    }
}
