//! The online demo: the desktop app's own commands, run without a window.
//!
//! A browser cannot reach Rust through Tauri's IPC, so the demo server
//! (src/bin/demo_server.rs) builds one headless Tauri app per visitor with
//! Tauri's mock runtime and hands each request to it. The commands, the db
//! layer and the rules are the ones a school runs — nothing here
//! re-implements them, which is what keeps the demo's numbers honest.
//!
//! Compiled only with the `demo` feature; the installer carries none of it.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindow, WebviewWindowBuilder};

use crate::commands::AppState;

/// Commands a visitor may not run, because they touch the server's disk:
/// `backup_to` writes and `stage_restore` reads wherever the caller says.
/// The screens that use them are hidden in the demo; this is the guard.
pub const REFUSED: &[&str] = &[
    "activate_app",
    "backup_now",
    "backup_to",
    "inspect_backup",
    "stage_restore",
    "cancel_restore",
];

/// The origin Tauri expects an app's own page to call from.
const ORIGIN: &str = if cfg!(windows) {
    "http://tauri.localhost"
} else {
    "tauri://localhost"
};

/// One visitor's copy of the demo school.
pub struct Session {
    /// Kept only so the app lives as long as the session. Behind a mutex
    /// because the mock runtime is not `Sync`; nothing ever locks it.
    _app: std::sync::Mutex<tauri::App<MockRuntime>>,
    window: WebviewWindow<MockRuntime>,
    dir: PathBuf,
}

impl Session {
    /// Opens `dir/tariqi.db`, already a copy of the demo school.
    ///
    /// Blocks: call it from a blocking thread, as `lib::run` opens its pool.
    pub fn open(dir: &Path) -> Result<Self, String> {
        let pool = tauri::async_runtime::block_on(crate::db::connect(&dir.join("tariqi.db")))
            .map_err(|e| format!("could not open the demo database: {e}"))?;
        let app = mock_builder()
            .invoke_handler(app_commands!())
            .build(mock_context(noop_assets()))
            .map_err(|e| format!("could not build the demo app: {e}"))?;
        // Unlocked: the demo is there to be tried, and its data is thrown
        // away within the hour.
        app.manage(AppState {
            pool,
            data_dir: dir.to_path_buf(),
            unlocked: AtomicBool::new(true),
        });
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .map_err(|e| format!("could not open the demo window: {e}"))?;
        Ok(Self {
            _app: std::sync::Mutex::new(app),
            window,
            dir: dir.to_path_buf(),
        })
    }

    /// Runs one command with its JSON arguments, as the screens send them.
    ///
    /// The error is the command's own (`{code, message}`), so the screens
    /// translate it exactly as they do on the desktop. Blocks until the
    /// command answers.
    pub fn invoke(&self, cmd: &str, args: Value) -> Result<Value, Value> {
        if REFUSED.contains(&cmd) {
            return Err(json!({ "code": "demo.unavailable", "message": cmd }));
        }
        let url = ORIGIN
            .parse()
            .map_err(|e| json!({ "code": "error.internal", "message": format!("{e}") }))?;
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url,
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.into(),
        };
        match get_ipc_response(&self.window, request)? {
            InvokeResponseBody::Json(text) => serde_json::from_str(&text)
                .map_err(|e| json!({ "code": "error.internal", "message": format!("{e}") })),
            InvokeResponseBody::Raw(_) => {
                Err(json!({ "code": "error.internal", "message": "binary response" }))
            }
        }
    }

    /// Closes the database and deletes the visitor's copy.
    pub fn close(self) {
        let pool = self.window.state::<AppState>().pool.clone();
        tauri::async_runtime::block_on(pool.close());
        let dir = self.dir.clone();
        drop(self);
        let _ = std::fs::remove_dir_all(dir);
    }
}
