//! Tauri commands.
//!
//! Deliberately thin: deserialize, authorise, call the domain or db layer,
//! serialize. No business rules live here. See CLAUDE.md.

pub mod backup;
pub mod candidates;
pub mod exams;
pub mod reports;
pub mod training;

use std::sync::atomic::{AtomicBool, Ordering};

use sqlx::SqlitePool;

/// Shared application state, registered with Tauri at startup.
pub struct AppState {
    pub pool: SqlitePool,
    /// Where the database and its backups live.
    pub data_dir: std::path::PathBuf,
    /// Whether the owner's code has been typed on this PC (src/license).
    pub unlocked: AtomicBool,
}

impl AppState {
    /// Called first by every command that adds or changes a record. A locked
    /// copy reads everything and can still be backed up, but writes nothing:
    /// enforced here, because the screen alone can be got around.
    pub fn require_unlocked(&self) -> Result<(), crate::error::AppError> {
        if self.unlocked.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(crate::error::AppError::validation("license.locked"))
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseStatus {
    /// Whether this build has a lock at all.
    pub required: bool,
    pub unlocked: bool,
    /// This PC's number, which the school sends to get its key.
    pub pc_code: String,
    /// Who the key was sold to, shown in the app. `None` on a PC unlocked
    /// by the old code, which named nobody.
    pub school: Option<String>,
}

fn license_status_of(state: &AppState) -> LicenseStatus {
    LicenseStatus {
        required: crate::license::required(),
        unlocked: state.unlocked.load(Ordering::SeqCst),
        pc_code: crate::license::pc_code(),
        school: crate::license::license(&state.data_dir).map(|l| l.school),
    }
}

#[tauri::command]
pub fn license_status(state: tauri::State<'_, AppState>) -> LicenseStatus {
    license_status_of(&state)
}

/// Check a pasted activation key and, if it was made for this PC, unlock it
/// for good.
#[tauri::command]
pub fn activate_app(
    state: tauri::State<'_, AppState>,
    key: String,
) -> crate::error::CommandResult<LicenseStatus> {
    crate::license::activate(&state.data_dir, &key)?;
    state.unlocked.store(true, Ordering::SeqCst);
    Ok(license_status_of(&state))
}

/// Returns the application version, for About and for a diagnostics report.
/// Also the smoke test that the Rust↔JS bridge is wired up.
#[tauri::command]
pub fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// SQLite integrity check, for a future health screen.
#[tauri::command]
pub async fn database_health(
    state: tauri::State<'_, AppState>,
) -> crate::error::CommandResult<String> {
    Ok(crate::db::integrity_check(&state.pool).await?)
}

/// Whether the system clock can be trusted. Shown as a banner when it cannot.
#[tauri::command]
pub async fn clock_status(
    state: tauri::State<'_, AppState>,
) -> crate::error::CommandResult<crate::db::health::ClockStatus> {
    Ok(crate::db::health::clock_status(&state.pool).await?)
}
