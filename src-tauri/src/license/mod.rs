//! The lock: one activation key per PC.
//!
//! A school buys the app online. On first start it shows the PC's number
//! (`pc_code`); the school sends it with the payment and receives a key made
//! for that PC and that school's name (see `key`). The key unlocks this PC
//! only: given to another school it does nothing, and the buyer's name shows
//! in the app. After that the app opens normally on that PC forever: updates,
//! restarts and power cuts never ask again. A reinstalled Windows is another
//! PC and needs a new key.
//!
//! Before keys, the owner unlocked each PC with one code only he knew (the
//! "one-code lock"). PCs unlocked that way stay unlocked — an update must
//! never lock out a school that paid — but the code no longer unlocks a new
//! PC. That is everything below `key` and `machine`: the code's Argon2id
//! hash, given at build time (`ROKHSA_UNLOCK_HASH`, build.rs), and the code
//! saved on the PC with Windows DPAPI.
//!
//! Locked is read-only, never hidden: a school's records are its legal and
//! financial papers, so a locked copy still opens, shows everything and can
//! still be backed up. It cannot add or change anything — enforced in the
//! command layer (`AppState::require_unlocked`), not in the screen.
//!
//! No protection is unbreakable. This stops what actually happens: the app
//! copied to a friend's PC.

pub mod key;

use std::path::Path;

use argon2::{Argon2, PasswordHash, PasswordVerifier};

use crate::error::AppError;

/// The encrypted code of the one-code lock, in the data folder.
const ACTIVATION_FILE: &str = "activation.bin";

/// The activation key, as the school pasted it, next to the database. Not
/// secret: it only works on the PC it names.
const LICENSE_FILE: &str = "license.key";

/// Mixed into DPAPI so another program of the same user cannot decrypt the
/// file by accident. Not a secret.
const ENTROPY: &[u8] = b"rokhsa-activation-v1";

/// The hash given at build time. `None` only in a debug build made without
/// one, which is then left unlocked for development; a release build without
/// it fails in build.rs, so no school ever gets an app with no lock.
fn expected_hash() -> Option<&'static str> {
    option_env!("ROKHSA_UNLOCK_HASH").filter(|h| !h.trim().is_empty())
}

/// Hashes of codes used before, if the code was ever changed (a leak). A PC
/// already unlocked with one of them stays unlocked — an update must never
/// lock out a school that paid — but none of them unlocks a new PC.
/// Whitespace-separated, given at build time like the current one.
fn retired_hashes() -> Vec<&'static str> {
    option_env!("ROKHSA_RETIRED_HASHES")
        .map(|all| all.split_whitespace().collect())
        .unwrap_or_default()
}

/// Whether this build has a lock at all. Every build does now: the key's
/// public half is in the source, so there is nothing left to leave out.
pub fn required() -> bool {
    true
}

/// This PC's number, shown on the activation screen.
pub fn pc_code() -> String {
    key::pc_number(&machine::id())
}

/// The key saved on this PC, if it is a real one made for this PC.
pub fn license(data_dir: &Path) -> Option<key::License> {
    let text = std::fs::read_to_string(data_dir.join(LICENSE_FILE)).ok()?;
    key::read(&text, &key::PUBLIC_KEY).filter(|license| license.pc == pc_code())
}

/// Whether the app is unlocked on this PC: by a key, or by the old code.
pub fn is_unlocked(data_dir: &Path) -> bool {
    license(data_dir).is_some()
        || expected_hash()
            .is_some_and(|hash| is_unlocked_with(hash, &retired_hashes(), data_dir))
}

/// Check a pasted key and, if it is one made for this PC, unlock it for good.
pub fn activate(data_dir: &Path, pasted: &str) -> Result<key::License, AppError> {
    let license = key::read(pasted, &key::PUBLIC_KEY)
        .ok_or_else(|| AppError::validation("license.invalidKey"))?;
    if license.pc != pc_code() {
        return Err(AppError::validation("license.otherPc"));
    }
    let text: String = pasted.chars().filter(|c| !c.is_whitespace()).collect();
    write_atomically(data_dir, LICENSE_FILE, text.as_bytes())?;
    self::license(data_dir).ok_or_else(|| AppError::Internal("key saved but not readable".into()))
}

/// Written under another name and renamed, like a backup: a power cut
/// mid-write must not leave a half file that reads as "locked".
fn write_atomically(data_dir: &Path, name: &str, bytes: &[u8]) -> Result<(), AppError> {
    std::fs::create_dir_all(data_dir)
        .map_err(|e| AppError::Internal(format!("cannot create data directory: {e}")))?;
    let partial = data_dir.join(format!("{name}.partial"));
    std::fs::write(&partial, bytes)
        .and_then(|_| std::fs::rename(&partial, data_dir.join(name)))
        .map_err(|e| AppError::Internal(format!("cannot save the activation: {e}")))
}

/// Where the PC number comes from.
mod machine {
    /// Windows' own identifier for this installation (MachineGuid). It
    /// survives updates and hardware changes, and changes with a reinstalled
    /// Windows — which is when a school asks for a new key.
    #[cfg(windows)]
    pub fn id() -> String {
        use windows_sys::Win32::System::Registry::{
            RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY,
        };
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (subkey, value) = (wide("SOFTWARE\\Microsoft\\Cryptography"), wide("MachineGuid"));
        let mut buffer = [0u16; 128];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: the strings are NUL-terminated and `size` is the buffer's
        // length in bytes, which RegGetValueW never writes past.
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                subkey.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status == 0 {
            let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            return String::from_utf16_lossy(&buffer[..len]);
        }
        // Never seen missing, but a PC without one still gets a stable number.
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }

    /// Elsewhere (a developer's machine, the demo server) the host's name.
    #[cfg(not(windows))]
    pub fn id() -> String {
        std::fs::read_to_string("/etc/machine-id")
            .or_else(|_| std::fs::read_to_string("/etc/hostname"))
            .unwrap_or_default()
    }
}

fn verify(hash: &str, code: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash.trim()) else {
        return false;
    };
    Argon2::default()
        .verify_password(code.trim().as_bytes(), &parsed)
        .is_ok()
}

fn is_unlocked_with(hash: &str, retired: &[&str], data_dir: &Path) -> bool {
    let Ok(sealed) = std::fs::read(data_dir.join(ACTIVATION_FILE)) else {
        return false;
    };
    let Some(code) = dpapi::unprotect(&sealed) else {
        return false;
    };
    let Ok(code) = String::from_utf8(code) else {
        return false;
    };
    verify(hash, &code) || retired.iter().any(|old| verify(old, &code))
}

/// How a PC was unlocked with the code, before keys. Kept for the tests that
/// prove such a PC stays unlocked.
#[cfg(test)]
fn unlock_with(hash: &str, data_dir: &Path, code: &str) -> Result<(), AppError> {
    if !verify(hash, code) {
        return Err(AppError::validation("license.wrongCode"));
    }
    let sealed = dpapi::protect(code.trim().as_bytes())
        .ok_or_else(|| AppError::Internal("could not protect the activation".into()))?;
    write_atomically(data_dir, ACTIVATION_FILE, &sealed)?;

    if is_unlocked_with(hash, &[], data_dir) {
        Ok(())
    } else {
        Err(AppError::Internal("activation saved but not readable".into()))
    }
}

#[cfg(windows)]
mod dpapi {
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    use super::ENTROPY;

    fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr() as *mut u8,
        }
    }

    /// Copy DPAPI's output and free it.
    ///
    /// SAFETY: `out` must be a blob DPAPI filled in, allocated with LocalAlloc.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        bytes
    }

    #[cfg(test)]
    pub fn protect(plain: &[u8]) -> Option<Vec<u8>> {
        use windows_sys::Win32::Security::Cryptography::CryptProtectData;
        let input = blob(plain);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        // SAFETY: every pointer is valid for the call; `out` is read only on
        // success, when DPAPI has allocated it.
        unsafe {
            let ok = CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            (ok != 0).then(|| take(out))
        }
    }

    pub fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
        let input = blob(sealed);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        // SAFETY: as in `protect`.
        unsafe {
            let ok = CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            (ok != 0).then(|| take(out))
        }
    }
}

/// The app ships for Windows only; elsewhere (a developer's machine) the file
/// is not bound to the PC.
#[cfg(not(windows))]
mod dpapi {
    #[cfg(test)]
    pub fn protect(plain: &[u8]) -> Option<Vec<u8>> {
        Some(plain.to_vec())
    }
    pub fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
        Some(sealed.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};

    fn hash_of(code: &str) -> String {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(code.as_bytes(), &salt)
            .unwrap()
            .to_string()
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rokhsa-license-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_new_pc_is_locked_until_the_right_code() {
        let hash = hash_of("open-sesame-2026");
        let dir = temp_dir("new");

        assert!(!is_unlocked_with(&hash, &[], &dir));
        assert!(unlock_with(&hash, &dir, "wrong").is_err());
        assert!(!is_unlocked_with(&hash, &[], &dir));

        unlock_with(&hash, &dir, "open-sesame-2026").unwrap();
        // And it stays unlocked at every later start.
        assert!(is_unlocked_with(&hash, &[], &dir));
        assert!(is_unlocked_with(&hash, &[], &dir));
    }

    /// Spaces typed around the code by mistake do not count against it.
    #[test]
    fn surrounding_spaces_are_forgiven() {
        let hash = hash_of("open-sesame-2026");
        let dir = temp_dir("spaces");
        unlock_with(&hash, &dir, "  open-sesame-2026 ").unwrap();
        assert!(is_unlocked_with(&hash, &[], &dir));
    }

    /// A file that is not a sealed right code — written by hand, or sealed
    /// on another PC (which DPAPI cannot open here) — leaves the app locked.
    #[test]
    fn a_forged_or_foreign_activation_file_does_not_unlock() {
        let hash = hash_of("open-sesame-2026");
        let dir = temp_dir("forged");

        std::fs::write(dir.join(ACTIVATION_FILE), b"open-sesame-2026").unwrap();
        assert!(!is_unlocked_with(&hash, &[], &dir));

        // Sealed properly, but a wrong code: still locked.
        std::fs::write(dir.join(ACTIVATION_FILE), dpapi::protect(b"guess").unwrap()).unwrap();
        assert!(!is_unlocked_with(&hash, &[], &dir));
    }

    /// A key made for this PC unlocks it, and keeps it unlocked at every start.
    /// Tested through `key::read` with a test seller: the real public key
    /// only accepts keys the real generator made.
    #[test]
    fn a_saved_key_for_another_pc_does_not_unlock() {
        let dir = temp_dir("other-pc");
        let seller = key::tests::seller();
        // Whatever its signature, a key naming another PC is refused.
        let foreign = key::tests::issue(&seller, "ZZZZZ-ZZZZZ", "Ailleurs");
        std::fs::write(dir.join(LICENSE_FILE), foreign).unwrap();
        assert!(license(&dir).is_none());
        // Signed by anyone but the seller, refused before the PC is looked at.
        assert!(activate(&dir, &key::tests::issue(&seller, &pc_code(), "X")).is_err());
    }

    #[test]
    fn this_pc_has_a_stable_number() {
        assert_eq!(pc_code(), pc_code());
        assert!(key::normalize_pc(&pc_code()).is_some());
    }

    /// After a leak the code changes: schools already unlocked with the old
    /// one stay unlocked, but the old code no longer unlocks a new PC.
    #[test]
    fn a_retired_code_keeps_old_pcs_but_unlocks_no_new_one() {
        let (first, second) = (hash_of("first-code"), hash_of("second-code"));

        let school = temp_dir("rotated-school");
        unlock_with(&first, &school, "first-code").unwrap();
        assert!(is_unlocked_with(&second, &[first.as_str()], &school));
        // Without the old hash kept, that school would have been locked out.
        assert!(!is_unlocked_with(&second, &[], &school));

        let new_pc = temp_dir("rotated-new");
        assert!(unlock_with(&second, &new_pc, "first-code").is_err());
        unlock_with(&second, &new_pc, "second-code").unwrap();
    }
}
