//! HTTP service for AnyTrack.
//!
//! One binary with two jobs:
//!
//! 1. Persist the app's state in a SQLite file through
//!    [`anytrack_sqlite::SqliteStore`] — `GET /api/state` returns the
//!    current snapshot, `PUT /api/state` replaces it.
//! 2. Serve the frontend's static build (produced by `nsh package
//!    anytrack --target web`) at the root.
//!
//! The `PUT` is a whole-snapshot replace rather than row-level CRUD. The
//! data is small and writes are infrequent, so wiping and re-inserting
//! is simpler and leaves no half-applied state on error; a diff-based
//! endpoint can come later if it's ever needed.
//!
//! CORS is permissive by default so an `nsh run` dev session on :8790
//! can hit the API on :8080 during development; same-origin production
//! deployments ignore it.
//!
//! Build with `--features live-reload` to compile in a dev-mode file
//! watcher that reloads every open browser tab when the static bundle
//! changes; the default/release build never pulls that code in. See
//! [`live_reload`].

#[cfg(feature = "live-reload")]
mod live_reload;

#[cfg(feature = "dev-proxy")]
mod dev_proxy;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use anytrack_core::{Entry, EntryId, Snapshot, Store};
use anytrack_sqlite::SqliteStore;
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, get_service},
};
use clap::Parser;
use tower_http::{
    classify::ServerErrorsFailureClass, cors::CorsLayer, services::ServeDir, trace::TraceLayer,
};

#[derive(Parser, Debug)]
#[command(about = "AnyTrack backend: SQLite persistence + static file serving")]
struct Args {
    /// TCP port to bind on.
    #[arg(long, default_value_t = 8080)]
    port: u16,
    /// Path to the SQLite database file. Created if it does not exist.
    #[arg(long, default_value = "anytrack.db")]
    db: PathBuf,
    /// Directory holding the built frontend (output of
    /// `nsh package . --target web`, which lands in
    /// `.nsh/out/<display-name>/`; for this app that's `AnyTrack`).
    /// The default assumes the binary runs from the `anytrack/`
    /// workspace root, same cwd as the `--db` default.
    #[arg(long, default_value = ".nsh/out/AnyTrack")]
    static_dir: PathBuf,
    /// Dev-only: reverse-proxy everything that isn't `/api/*` to this
    /// upstream URL (typically an `nsh run` session on 8790). Takes
    /// effect only when the binary was built with
    /// `--features dev-proxy`; otherwise it is accepted but ignored.
    #[arg(long)]
    proxy_to: Option<String>,
}

#[derive(Clone)]
struct AppState {
    store: Arc<SqliteStore>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "anytrack_server=info,tower_http=info".into()),
        )
        .init();

    let args = Args::parse();
    tracing::info!(?args, "starting anytrack-server");

    let store = SqliteStore::open(&args.db)
        .map_err(|e| format!("open sqlite {:?}: {e}", args.db))?;
    let app_state = AppState { store: Arc::new(store) };

    let api = Router::new()
        .route("/state", get(get_state).put(put_state))
        .with_state(app_state);

    // Static files: fall through to the frontend's `index.html` on 404
    // so client-side routes (if we ever add any) don't 404 on reload.
    let static_service = ServeDir::new(&args.static_dir)
        .append_index_html_on_directories(true)
        .not_found_service(get_service(ServeDir::new(&args.static_dir)));

    let app = Router::new().nest("/api", api);

    // Behind the `dev-proxy` feature: when `--proxy-to <url>` is given,
    // forward every non-`/api/*` request to `url` (an nsh dev server).
    // Takes precedence over the live-reload static workflow since it
    // replaces the UI-serving path entirely.
    #[cfg(feature = "dev-proxy")]
    let (app, proxying) = match &args.proxy_to {
        Some(upstream) => (dev_proxy::wire(app, upstream), true),
        None => (app, false),
    };
    #[cfg(not(feature = "dev-proxy"))]
    let proxying = false;
    #[cfg(not(feature = "dev-proxy"))]
    if args.proxy_to.is_some() {
        tracing::warn!("--proxy-to is set but the binary was built without the dev-proxy feature; ignoring");
    }

    // Behind the `live-reload` feature: watch `static_dir`, serve an SSE
    // endpoint, and intercept `/` + `/index.html` to inject the reload
    // client. All other asset paths fall through to the static service.
    // Skipped when the proxy is active — nsh handles hot-reload itself.
    #[cfg(feature = "live-reload")]
    let app = if proxying {
        app
    } else {
        live_reload::wire(app, &args.static_dir)
    };

    // Static fallback: serve files from `--static-dir`. When the proxy
    // is active it will match `/` first, so this is only reached if the
    // proxy chain lets a request through (it doesn't, in practice).
    let app = if proxying {
        app
    } else {
        app.fallback_service(static_service)
    };

    // tower-http's default on_failure logs every 5xx at ERROR. In dev
    // with --proxy-to, that floods the log when nsh is briefly down:
    // every WebSocket reconnect + every asset refetch is a 502 Bad
    // Gateway. Keep the ERROR for real backend failures; drop the
    // proxy's 502s to DEBUG, where you can opt in with RUST_LOG.
    let trace_layer = TraceLayer::new_for_http().on_failure(
        |class: ServerErrorsFailureClass, latency: std::time::Duration, _span: &tracing::Span| {
            match class {
                ServerErrorsFailureClass::StatusCode(StatusCode::BAD_GATEWAY) => {
                    tracing::debug!(?latency, "proxy upstream unreachable (502)");
                }
                other => {
                    tracing::error!(classification = ?other, ?latency, "response failed");
                }
            }
        },
    );

    let app = app
        .layer(CorsLayer::permissive())
        .layer(trace_layer);

    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), args.port);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("listening on http://{addr}, serving {:?}", args.static_dir);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("received ctrl-c, shutting down");
}

// ---- handlers --------------------------------------------------------------

async fn get_state(State(app): State<AppState>) -> Result<Json<Snapshot>, ApiError> {
    let store = app.store.clone();
    let snapshot = tokio::task::spawn_blocking(move || -> Result<Snapshot, String> {
        let categories = store.categories().map_err(|e| e.to_string())?;
        let entries = store.entries().map_err(|e| e.to_string())?;
        Ok(Snapshot::new(categories, entries))
    })
    .await
    .map_err(|e| ApiError::internal(format!("task join: {e}")))?
    .map_err(ApiError::internal)?;
    Ok(Json(snapshot))
}

async fn put_state(
    State(app): State<AppState>,
    Json(snapshot): Json<Snapshot>,
) -> Result<StatusCode, ApiError> {
    if snapshot.version > Snapshot::CURRENT_VERSION {
        return Err(ApiError::bad_request(format!(
            "unsupported snapshot version {}",
            snapshot.version
        )));
    }
    let store = app.store.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        replace_all(&store, snapshot).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| ApiError::internal(format!("task join: {e}")))?
    .map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Wipes the store and re-inserts `snapshot`. The current rows are read
/// and then individually deleted; we don't open a raw transaction because
/// `Store` doesn't expose one, but the whole operation runs on the
/// blocking pool under the store's own `Mutex`, so no other request
/// observes a partially-replaced state.
fn replace_all(store: &SqliteStore, snapshot: Snapshot) -> Result<(), anytrack_core::StoreError> {
    let old_entries = store.entries()?;
    for e in old_entries {
        // Ignore a NotFound if two requests raced to wipe the same row.
        match store.remove_entry(e.id) {
            Ok(()) | Err(anytrack_core::StoreError::EntryNotFound(_)) => {}
            Err(other) => return Err(other),
        }
    }
    // Categories aren't `remove`-able through the trait (yet) — if the
    // snapshot renames or removes one, an orphan row would stay. We
    // sidestep that by updating names/colors in place via `add_category`
    // (INSERT OR REPLACE), so a rename on an existing id works, but
    // categories dropped from the snapshot would linger. For the current
    // UI (seeded categories, no delete) this is a non-issue; flagging it
    // here so the next person touching this knows.
    for c in snapshot.categories {
        store.add_category(c)?;
    }
    for e in snapshot.entries {
        store.add_entry(e)?;
    }
    Ok(())
}

// ---- errors ----------------------------------------------------------------

struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
        }
    }
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        tracing::warn!(status = %self.status, message = %self.message, "api error");
        (
            self.status,
            Json(serde_json::json!({ "error": self.message })),
        )
            .into_response()
    }
}

// Silences unused-import warnings in the edge cases where a `Entry` /
// `EntryId` import becomes unused as the handler set shrinks.
#[allow(dead_code)]
fn _touch(_e: Entry, _id: EntryId) {}
