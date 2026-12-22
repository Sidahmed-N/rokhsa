//! Activation keys: one per PC, signed by the seller.
//!
//! A school buys the app, reads its PC number off the activation screen and
//! sends it with the payment. The seller's key generator (tools/keygen) signs
//! that number and the school's name with Ed25519, and the school pastes the
//! result. This file checks it against the public half of the seller's key,
//! which is all the app holds: a key cannot be made, or changed to another PC
//! or name, without the private half, which never leaves the seller.
//!
//! The format, which tools/keygen/server.mjs writes and must match:
//!
//!     RKH1-<payload>.<signature>
//!
//! both in unpadded base64url; the payload is JSON
//! `{"pc":"ABCDE-FGHJK","school":"…","issued":"YYYY-MM-DD"}` and the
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
    /// The school it was sold to, shown in the app.
    pub school: String,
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
/// dashes, spaces, an O for a 0, an I or L for a 1. `None` if it is not one.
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
    Some(format!("{}-{}", &digits[..5], &digits[5..]))
}

/// The PC number for a machine identifier: fifty bits of its SHA-256, in the
/// alphabet above. Short enough to read out over the phone; the identifier
/// itself is never shown.
pub fn pc_number(machine_id: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(format!("rokhsa-pc-v1:{}", machine_id.trim().to_lowercase()));
    let mut bits = u64::from_be_bytes([
        hash[0], hash[1], hash[2], hash[3], hash[4], hash[5], hash[6], hash[7],
    ]) >> 14;
    let mut digits = [0u8; 10];
    for digit in digits.iter_mut().rev() {
        *digit = ALPHABET[(bits & 31) as usize];
        bits >>= 5;
    }
    let digits = String::from_utf8_lossy(&digits).into_owned();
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
    pub fn issue(signer: &SigningKey, pc: &str, school: &str) -> String {
        let payload = serde_json::json!({ "pc": pc, "school": school, "issued": "2026-12-22" })
            .to_string();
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

    #[test]
    fn a_key_the_seller_signed_reads_back() {
        let key = issue(&seller(), "ABCDE-FGHJK", "Auto-École El Amel");
        let license = read(&key, &public()).unwrap();
        assert_eq!(license.pc, "ABCDE-FGHJK");
        assert_eq!(license.school, "Auto-École El Amel");
    }

    #[test]
    fn a_key_wrapped_by_a_messaging_app_still_reads() {
        let key = issue(&seller(), "ABCDE-FGHJK", "مدرسة الأمل");
        let wrapped: String = key
            .chars()
            .collect::<Vec<_>>()
            .chunks(37)
            .map(|c| c.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n ");
        assert_eq!(read(&wrapped, &public()).unwrap().school, "مدرسة الأمل");
    }

    #[test]
    fn a_key_made_with_another_private_key_is_refused() {
        let forger = SigningKey::from_bytes(&[9u8; 32]);
        assert!(read(&issue(&forger, "ABCDE-FGHJK", "X"), &public()).is_none());
    }

    /// Changing the PC number or the name inside a real key breaks it: the
    /// signature no longer matches the bytes.
    #[test]
    fn a_key_with_its_contents_changed_is_refused() {
        let key = issue(&seller(), "ABCDE-FGHJK", "Auto-École El Amel");
        let (payload, signature) = key.strip_prefix(PREFIX).unwrap().split_once('.').unwrap();
        let text = String::from_utf8(URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap();
        let altered = text.replace("ABCDE-FGHJK", "ZZZZZ-ZZZZZ");
        let forged = format!("{PREFIX}{}.{signature}", URL_SAFE_NO_PAD.encode(altered));
        assert!(read(&forged, &public()).is_none());
    }

    #[test]
    fn junk_and_cut_short_keys_are_refused() {
        let key = issue(&seller(), "ABCDE-FGHJK", "X");
        for bad in ["", "hello", "RKH1-", "RKH1-abc.def", &key[..key.len() - 4]] {
            assert!(read(bad, &public()).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_pc_number_read_over_the_phone_is_forgiven() {
        assert_eq!(normalize_pc("abcde fghjk").as_deref(), Some("ABCDE-FGHJK"));
        assert_eq!(normalize_pc("0O1IL-23456").as_deref(), Some("00111-23456"));
        assert_eq!(normalize_pc("ABCDE-FGHJ"), None);
        assert_eq!(normalize_pc("ABCDE-FGHJU"), None);
    }

    #[test]
    fn the_same_machine_always_gets_the_same_number() {
        let a = pc_number("4c4c4544-0042-3510-8051-b4c04f4e3432");
        assert_eq!(a, pc_number(" 4C4C4544-0042-3510-8051-B4C04F4E3432 "));
        assert_ne!(a, pc_number("4c4c4544-0042-3510-8051-b4c04f4e3433"));
        assert_eq!(normalize_pc(&a).as_deref(), Some(a.as_str()));
    }
}
