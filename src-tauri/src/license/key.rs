//! Activation keys: one per PC, signed by the seller.
//!
//! A school buys the app, reads its PC number off the activation screen and
//! sends it with the payment. The seller's key generator (tools/keygen) signs
//! that number with Ed25519, and the school pastes the result. This file checks
//! it against the public half of the seller's key, which is all the app holds:
//! a key cannot be made, or moved to another PC, without the private half,
//! which never leaves the seller.
//!
//! The format, which tools/keygen/worker.js writes and must match:
//!
//! `RKH1-<payload>.<signature>`,
//!
//! both in unpadded base64url; the payload is JSON
//! `{"pc":"ABCDE-FGHJK","issued":"YYYY-MM-DD"}` and the
//! signature covers its exact bytes. Whitespace anywhere is ignored, because
//! WhatsApp and email wrap a long line wherever they like.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;

/// The public half of the seller's key. The private half is in
/// `%USERPROFILE%\.tauri\rokhsa-license.key` on the owner's PC and in the key
/// generator's settings — never in this repository.
pub const PUBLIC_KEY: [u8; 32] = [
    0x44, 0x92, 0xd1, 0x2c, 0x91, 0xa0, 0x0f, 0x80, 0xda, 0xed, 0x31, 0xe6, 0x0c, 0x66, 0xd3, 0xab,
    0xc7, 0x42, 0x84, 0x3a, 0x1c, 0x6f, 0x23, 0x31, 0x02, 0xea, 0x9d, 0x1a, 0x2e, 0x63, 0x4d, 0x7e,
];

const PREFIX: &str = "RKH1-";

/// What a valid key says.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct License {
    /// The PC number it was made for, as `normalize_pc` writes it.
    pub pc: String,
    pub issued: String,
}

/// Reads a key and checks its signature. `None` for anything that is not a
/// key the seller signed: mistyped, cut short, or altered.
pub fn read(key: &str, public: &[u8; 32]) -> Option<License> {
    let key: String = key.chars().filter(|c| !c.is_whitespace()).collect();
    let (payload, signature) = key.strip_prefix(PREFIX)?.split_once('.')?;
    let payload = URL_SAFE_NO_PAD.decode(payload).ok()?;
    let signature: [u8; 64] = URL_SAFE_NO_PAD.decode(signature).ok()?.try_into().ok()?;

    let public = VerifyingKey::from_bytes(public).ok()?;
    public
        .verify_strict(&payload, &Signature::from_bytes(&signature))
        .ok()?;

    let mut license: License = serde_json::from_slice(&payload).ok()?;
    license.pc = normalize_pc(&license.pc)?;
    Some(license)
}

/// The digits of a PC number, the way they are compared.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Writes a PC number the one way it is compared: `ABCDE-FGHJK`. Forgives
/// what a number read over the phone picks up — lower case, missing or extra
/// dashes, spaces, an O for a 0, an I or L for a 1. `None` if it is not one,
/// including when its last two characters do not match the first eight: a
/// mistyped number is caught where it is typed, not by the school after the
/// key was sent.
pub fn normalize_pc(raw: &str) -> Option<String> {
    let digits: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        })
        .collect();
    if digits.len() != 10 || !digits.bytes().all(|b| ALPHABET.contains(&b)) {
        return None;
    }
    if digits[8..] != check(&digits[..8]) {
        return None;
    }
    Some(format!("{}-{}", &digits[..5], &digits[5..]))
}

/// The two check characters of a PC number: ten bits of a SHA-256 of its
/// first eight. One wrong character, or two swapped, is caught all but once
/// in a thousand.
fn check(first_eight: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(format!("rokhsa-pc-check:{first_eight}"));
    let bits = (u16::from(hash[0]) << 2) | (u16::from(hash[1]) >> 6);
    [ALPHABET[(bits >> 5) as usize], ALPHABET[(bits & 31) as usize]]
        .iter()
        .map(|&b| b as char)
        .collect()
}

/// The PC number for a machine identifier: forty bits of its SHA-256 in the
/// alphabet above, then two check characters. Short enough to read out over
/// the phone; the identifier itself is never shown.
pub fn pc_number(machine_id: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(format!("rokhsa-pc-v1:{}", machine_id.trim().to_lowercase()));
    let mut bits = u64::from_be_bytes([0, 0, 0, hash[0], hash[1], hash[2], hash[3], hash[4]]);
    let mut digits = [0u8; 8];
    for digit in digits.iter_mut().rev() {
        *digit = ALPHABET[(bits & 31) as usize];
        bits >>= 5;
    }
    let first = String::from_utf8_lossy(&digits).into_owned();
    let digits = format!("{first}{}", check(&first));
    format!("{}-{}", &digits[..5], &digits[5..])
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    /// A test seller. The real private key is nowhere near the tests.
    pub fn seller() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    /// A key signed by `signer`, in the generator's format.
    pub fn issue(signer: &SigningKey, pc: &str) -> String {
        let payload = serde_json::json!({ "pc": pc, "issued": "2026-12-22" }).to_string();
        let signature = signer.sign(payload.as_bytes());
        format!(
            "{PREFIX}{}.{}",
            URL_SAFE_NO_PAD.encode(payload),
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        )
    }

    fn public() -> [u8; 32] {
        seller().verifying_key().to_bytes()
    }

    /// A real PC number: the made-up ones fail their own check.
    pub fn some_pc() -> String {
        pc_number("4c4c4544-0042-3510-8051-b4c04f4e3432")
    }

    #[test]
    fn a_key_the_seller_signed_reads_back() {
        let pc = some_pc();
        assert_eq!(read(&issue(&seller(), &pc), &public()).unwrap().pc, pc);
    }

    /// Keys made before the school name was dropped still read.
    #[test]
    fn a_key_carrying_a_school_name_still_reads() {
        let payload = serde_json::json!({ "pc": some_pc(), "school": "X", "issued": "2026-12-22" })
            .to_string();
        let signature = seller().sign(payload.as_bytes());
        let key = format!(
            "{PREFIX}{}.{}",
            URL_SAFE_NO_PAD.encode(payload),
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        );
        assert_eq!(read(&key, &public()).unwrap().pc, some_pc());
    }

    #[test]
    fn a_key_wrapped_by_a_messaging_app_still_reads() {
        let key = issue(&seller(), &some_pc());
        let wrapped: String = key
            .chars()
            .collect::<Vec<_>>()
            .chunks(37)
            .map(|c| c.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n ");
        assert_eq!(read(&wrapped, &public()).unwrap().pc, some_pc());
    }

    #[test]
    fn a_key_made_with_another_private_key_is_refused() {
        let forger = SigningKey::from_bytes(&[9u8; 32]);
        assert!(read(&issue(&forger, &some_pc()), &public()).is_none());
    }

    /// Changing the PC number inside a real key breaks it: the signature no
    /// longer matches the bytes.
    #[test]
    fn a_key_with_its_contents_changed_is_refused() {
        let pc = some_pc();
        let other = pc_number("another machine");
        let key = issue(&seller(), &pc);
        let (payload, signature) = key.strip_prefix(PREFIX).unwrap().split_once('.').unwrap();
        let text = String::from_utf8(URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap();
        let altered = text.replace(&pc, &other);
        let forged = format!("{PREFIX}{}.{signature}", URL_SAFE_NO_PAD.encode(altered));
        assert!(read(&forged, &public()).is_none());
    }

    #[test]
    fn junk_and_cut_short_keys_are_refused() {
        let key = issue(&seller(), &some_pc());
        for bad in ["", "hello", "RKH1-", "RKH1-abc.def", &key[..key.len() - 4]] {
            assert!(read(bad, &public()).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_pc_number_read_over_the_phone_is_forgiven() {
        let pc = some_pc();
        let sloppy = pc.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l");
        assert_eq!(normalize_pc(&sloppy).as_deref(), Some(pc.as_str()));
        assert_eq!(normalize_pc(&pc[..10]), None);
        assert_eq!(normalize_pc(&format!("{}U", &pc[..10])), None);
    }

    /// The point of the check characters: a number typed wrong is refused
    /// before a key is made for a PC that does not exist.
    #[test]
    fn a_mistyped_pc_number_is_refused() {
        let pc = some_pc().replace('-', "");
        let mut caught = 0;
        let mut tried = 0;
        for i in 0..10 {
            for &c in ALPHABET.iter() {
                if pc.as_bytes()[i] == c {
                    continue;
                }
                let mut typo = pc.clone().into_bytes();
                typo[i] = c;
                tried += 1;
                if normalize_pc(std::str::from_utf8(&typo).unwrap()).is_none() {
                    caught += 1;
                }
            }
        }
        // Ten bits of check: roughly one typo in a thousand slips through.
        assert!(caught * 100 >= tried * 99, "{caught}/{tried}");
        let swapped: String = [&pc[1..2], &pc[0..1], &pc[2..]].concat();
        if swapped != pc {
            assert_eq!(normalize_pc(&swapped), None);
        }
    }

    /// The generator (tools/keygen/worker.js) checks numbers with its own
    /// copy of this code. This number was worked out there: if this test
    /// fails, the two disagree and the generator refuses real PCs.
    #[test]
    fn a_pc_number_agrees_with_the_generator() {
        assert_eq!(pc_number("4c4c4544-0042-3510-8051-b4c04f4e3432"), "P5V2X-1CF4B");
    }

    #[test]
    fn the_same_machine_always_gets_the_same_number() {
        let a = pc_number("4c4c4544-0042-3510-8051-b4c04f4e3432");
        assert_eq!(a, pc_number(" 4C4C4544-0042-3510-8051-B4C04F4E3432 "));
        assert_ne!(a, pc_number("4c4c4544-0042-3510-8051-b4c04f4e3433"));
        assert_eq!(normalize_pc(&a).as_deref(), Some(a.as_str()));
    }
}
