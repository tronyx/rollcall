//! The codes a person types to prove they can read a log or a screen:
//! Rollcall's first-account setup code and a connector's pairing code, and
//! the connector's own setup code. Each is like `7KQ2-MX9P-4TRD`.

use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};

/// The longest code looked at, as typed: a code is 14 characters, and
/// people add spaces.
pub const MAX_TYPED: usize = 64;

/// Letters and digits that can't be mistaken for one another (no 0, O, 1
/// or I): 32 of them, so each random byte picks one evenly.
const LETTERS: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

/// A new code, such as `7KQ2-MX9P-4TRD`: 60 random bits.
pub fn new_setup_code() -> String {
    let mut bytes = [0u8; 12];
    OsRng.fill_bytes(&mut bytes);
    let letters: Vec<char> = bytes
        .iter()
        .map(|b| char::from(LETTERS[usize::from(b % 32)]))
        .collect();
    letters
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

/// The SHA-256 a code ([`new_setup_code`]) is kept and found by. The code
/// is taken as people type it: any case, with or without its dashes and
/// spaces. None for what can't be a code, which is never looked up.
pub fn pairing_code_hash(typed: &str) -> Option<Vec<u8>> {
    if typed.len() > MAX_TYPED {
        return None;
    }
    let plain: Vec<u8> = typed
        .bytes()
        .filter(|b| !matches!(b, b' ' | b'-'))
        .map(|b| b.to_ascii_uppercase())
        .collect();
    let code = plain.len() == 12 && plain.iter().all(|b| LETTERS.contains(b));
    code.then(|| Sha256::digest(&plain).to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_has_the_shape_and_letters() {
        for _ in 0..64 {
            let code = new_setup_code();
            assert_eq!(code.len(), 14, "{code}");
            for (i, b) in code.bytes().enumerate() {
                if i % 5 == 4 {
                    assert_eq!(b, b'-', "{code}");
                } else {
                    assert!(LETTERS.contains(&b), "{code}");
                }
            }
        }
    }

    #[test]
    fn a_pairing_code_is_hashed_as_it_is_typed() {
        let code = new_setup_code();
        let hash = pairing_code_hash(&code).unwrap();
        assert_eq!(hash.len(), 32);
        for typed in [
            code.to_lowercase(),
            code.replace('-', ""),
            code.replace('-', " "),
            format!("  {code} "),
        ] {
            assert_eq!(pairing_code_hash(&typed).as_ref(), Some(&hash), "{typed}");
        }
        assert_ne!(pairing_code_hash(&new_setup_code()), Some(hash));
        // What can't be a code isn't hashed at all.
        for not_one in [
            String::new(),
            "----".into(),
            code[..code.len() - 1].to_string(),
            format!("{code}2"),
            // 0, O, 1 and I are in no code.
            "0000-0000-0000".into(),
            "AAAA-BBBB-CCC\u{e9}".into(),
            format!("{code}{}", " ".repeat(MAX_TYPED)),
        ] {
            assert_eq!(pairing_code_hash(&not_one), None, "{not_one}");
        }
    }
}
