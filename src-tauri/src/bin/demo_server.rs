//! The online demo's web server: the built screens, and the app's own
//! commands behind `POST /api/<command>`. See src/demo.rs.
//!
//!     cargo run --release --features demo --bin demo_server
//!
//! Settings come from the environment:
//!   PORT               where to listen (default 8080)
//!   ROKHSA_DIST        the built screens, `npm run build:demo` (default ../dist)
//!   ROKHSA_DEMO_WORK   where the visitors' copies live (default: the temp folder)
//!   ROKHSA_SEED        the `seed` binary (default: next to this one)
//!
//! Every visitor gets their own copy of the demo school, made from a template
//! the `seed` binary fills each day, so the week on the calendar is always
//! this week. A copy is deleted after an hour without a click, which is also
//! what keeps the demo from serving as a free copy of the product.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Path as UrlPath, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use password_hash::rand_core::{OsRng, RngCore};
use serde_json::{json, Value};
use tokio::sync::OnceCell;
use tower_http::services::{ServeDir, ServeFile};

use tariqi_lib::demo::Session;

const COOKIE: &str = "rk_demo";
/// A copy left this long without a click is deleted.
const IDLE: Duration = Duration::from_secs(60 * 60);
/// More visitors than this at once and the one idle longest loses his copy:
/// the server stays small whatever happens to the link.
const MAX_SESSIONS: usize = 80;

struct Visitor {
    session: Arc<OnceCell<Arc<Session>>>,
    last: Instant,
}

struct Demo {
    visitors: Mutex<HashMap<String, Visitor>>,
    /// The day the template was filled for, and its path.
    template: tokio::sync::Mutex<Option<(String, PathBuf)>>,
    work: PathBuf,
    seed: PathBuf,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let dist = env("ROKHSA_DIST").unwrap_or_else(|| PathBuf::from("../dist"));
    let work = env("ROKHSA_DEMO_WORK").unwrap_or_else(|| std::env::temp_dir().join("rokhsa-demo"));
    let seed = match env("ROKHSA_SEED") {
        Some(path) => path,
        None => std::env::current_exe()?.with_file_name(if cfg!(windows) { "seed.exe" } else { "seed" }),
    };

    // Whatever a previous run left is stale: its visitors are gone.
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(work.join("visitors"))?;

    let demo = Arc::new(Demo {
        visitors: Mutex::new(HashMap::new()),
        template: tokio::sync::Mutex::new(None),
        work,
        seed,
    });
    // Filled now rather than on the first visit, so nobody waits for it.
    template(&demo).await?;

    tokio::spawn(sweep(demo.clone()));

    let screens = ServeDir::new(&dist).fallback(ServeFile::new(dist.join("index.html")));
    let app = Router::new()
        .route("/api/{command}", post(command))
        .with_state(demo)
        .fallback_service(screens)
        .layer(middleware::from_fn(issue_cookie));

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    println!("[demo] serving {} on port {port}", dist.display());
    axum::serve(listener, app).await?;
    Ok(())
}

/// Runs one command in the visitor's own copy.
async fn command(
    State(demo): State<Arc<Demo>>,
    UrlPath(command): UrlPath<String>,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Response {
    let Some(id) = cookie(&headers) else {
        return failure(StatusCode::UNAUTHORIZED, "demo.noSession");
    };
    let session = match session(&demo, &id).await {
        Ok(session) => session,
        Err(e) => {
            eprintln!("[demo] could not open a copy: {e}");
            return failure(StatusCode::SERVICE_UNAVAILABLE, "error.internal");
        }
    };
    let args = body.map(|Json(v)| v).unwrap_or_else(|| json!({}));
    let result = tokio::task::spawn_blocking(move || session.invoke(&command, args)).await;
    match result {
        Ok(Ok(value)) => Json(value).into_response(),
        Ok(Err(error)) => (StatusCode::BAD_REQUEST, Json(error)).into_response(),
        Err(_) => failure(StatusCode::INTERNAL_SERVER_ERROR, "error.internal"),
    }
}

fn failure(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({ "code": code, "message": code }))).into_response()
}

/// The visitor's copy, made on their first command. The screens fire several
/// commands at once when a page opens, so the copy is made once per visitor
/// whichever of them arrives first.
async fn session(demo: &Arc<Demo>, id: &str) -> Result<Arc<Session>, String> {
    let cell = {
        let mut visitors = demo.visitors.lock().map_err(|e| e.to_string())?;
        if !visitors.contains_key(id) && visitors.len() >= MAX_SESSIONS {
            let oldest = visitors.iter().min_by_key(|(_, v)| v.last).map(|(k, _)| k.clone());
            if let Some(oldest) = oldest.and_then(|k| visitors.remove(&k)) {
                retire(oldest);
            }
        }
        let visitor = visitors.entry(id.to_string()).or_insert_with(|| Visitor {
            session: Arc::new(OnceCell::new()),
            last: Instant::now(),
        });
        visitor.last = Instant::now();
        visitor.session.clone()
    };
    let session = cell
        .get_or_try_init(|| async {
            let template = template(demo).await?;
            let dir = demo.work.join("visitors").join(id);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            copy_school(&template, &dir.join("tariqi.db")).await?;
            let opened = tokio::task::spawn_blocking(move || Session::open(&dir))
                .await
                .map_err(|e| e.to_string())??;
            Ok::<_, String>(Arc::new(opened))
        })
        .await?;
    Ok(session.clone())
}

/// Today's template, filled by `seed` the first time it is asked for each day.
async fn template(demo: &Demo) -> Result<PathBuf, String> {
    let today = chrono::Utc::now().date_naive().format("%Y-%m-%d").to_string();
    let mut current = demo.template.lock().await;
    if let Some((day, path)) = current.as_ref() {
        if *day == today {
            return Ok(path.clone());
        }
    }
    let path = demo.work.join(format!("template-{today}.db"));
    let status = tokio::process::Command::new(&demo.seed)
        .arg(&path)
        .status()
        .await
        .map_err(|e| format!("could not run {}: {e}", demo.seed.display()))?;
    if !status.success() {
        return Err(format!("seed failed: {status}"));
    }
    println!("[demo] demo school filled for {today}");
    *current = Some((today, path.clone()));
    Ok(path)
}

/// A consistent copy of the template, through SQLite rather than a file copy:
/// the template is in WAL mode, and a copied file can miss what is in the -wal.
async fn copy_school(template: &Path, target: &Path) -> Result<(), String> {
    let pool = tariqi_lib::db::connect(template).await.map_err(|e| e.to_string())?;
    let result = sqlx::query("VACUUM INTO ?1")
        .bind(target.to_string_lossy().to_string())
        .execute(&pool)
        .await;
    pool.close().await;
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Deletes the copies nobody has touched for an hour.
async fn sweep(demo: Arc<Demo>) {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let idle: Vec<Visitor> = match demo.visitors.lock() {
            Ok(mut visitors) => {
                let stale: Vec<String> = visitors
                    .iter()
                    .filter(|(_, v)| v.last.elapsed() > IDLE)
                    .map(|(k, _)| k.clone())
                    .collect();
                stale.iter().filter_map(|k| visitors.remove(k)).collect()
            }
            Err(_) => continue,
        };
        for visitor in idle {
            retire(visitor);
        }
    }
}

/// Closes and deletes a copy, off the async workers.
fn retire(visitor: Visitor) {
    tokio::task::spawn_blocking(move || {
        if let Ok(cell) = Arc::try_unwrap(visitor.session) {
            if let Some(session) = cell.into_inner() {
                if let Ok(session) = Arc::try_unwrap(session) {
                    session.close();
                }
            }
        }
    });
}

/// The visitor's id from the cookie, if it is one this server could have made:
/// it names a folder, so nothing else is accepted.
fn cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().strip_prefix(&format!("{COOKIE}=")).map(str::to_string))
        .find(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Gives a visitor an id with the page itself, before the screens fire their
/// first commands, so those all land in one copy.
async fn issue_cookie(request: Request, next: Next) -> Response {
    let has_one = cookie(request.headers()).is_some();
    let mut response = next.run(request).await;
    if !has_one {
        let mut bytes = [0u8; 16];
        OsRng.fill_bytes(&mut bytes);
        let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let value = format!("{COOKIE}={id}; Path=/; HttpOnly; SameSite=Lax");
        if let Ok(value) = HeaderValue::from_str(&value) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}
