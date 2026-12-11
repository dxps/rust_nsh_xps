//! Dev-only browser live-reload, compiled in behind the
//! `live-reload` feature.
//!
//! Three moving parts:
//!
//! 1. A background file watcher (`notify`) on `static_dir`. A naive
//!    time-based debounce turns the burst of events a single
//!    `nsh package` run emits into one reload signal.
//! 2. An SSE endpoint at `GET /__live_reload` the browser connects to.
//!    EventSource auto-reconnects, so the backend can restart and the
//!    tab picks up its next change.
//! 3. A small `/__live_reload.js` client that is injected into
//!    `index.html` right before `</body>`. Keeping it in its own file
//!    (instead of inline) is CSP-friendly: `script-src 'self'` is
//!    enough.

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::{
    Router,
    extract::State,
    http::{HeaderValue, header},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::get,
};
use notify::{EventKind, RecursiveMode, Watcher};
use tokio::sync::{broadcast, mpsc};
use tokio_stream::{Stream, StreamExt, wrappers::BroadcastStream};

/// Inline JS served at `/__live_reload.js`. Kept tiny on purpose — it
/// opens an `EventSource`, reloads the page on each `reload` event,
/// and relies on EventSource's built-in reconnect for everything else.
const CLIENT_JS: &str = r#"(function () {
    var es = new EventSource('/__live_reload');
    es.addEventListener('reload', function () { location.reload(); });
})();
"#;

/// Snippet we splice into `index.html` right before `</body>`.
const INJECT_TAG: &str = "<script src=\"/__live_reload.js\" defer></script>";

/// Debounce window: wait this long after the last change event before
/// firing a reload, so a `nsh package` run that writes a dozen files
/// in quick succession becomes a single reload for every open tab.
const DEBOUNCE: Duration = Duration::from_millis(300);

/// Entry file the browser asks for at `/`; also what we wait on before
/// firing a reload so the tab never sees a mid-rebuild 404.
const ENTRY_FILE: &str = "index.html";

/// Minimal page returned at `/` when `index.html` isn't on disk yet
/// (first boot before the UI script has built anything, or the brief
/// window while `nsh package` wipes the output before writing the new
/// bundle). It carries the live-reload client, so as soon as the next
/// reload event fires the page replaces itself with the real one.
const REBUILDING_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <title>Rebuilding…</title>
    <style>
        html, body { height: 100%; margin: 0; }
        body { display: flex; align-items: center; justify-content: center;
               font: 14px/1.4 system-ui, sans-serif;
               color: #666; background: #111; color: #ccc; }
    </style>
</head>
<body>
    <p>Rebuilding… this page will reload itself.</p>
    <script src="/__live_reload.js" defer></script>
</body>
</html>
"#;

/// Shared state passed to the handlers below.
#[derive(Clone)]
struct LiveReload {
    tx: broadcast::Sender<()>,
    static_dir: PathBuf,
}

/// Attach the live-reload routes to `router` and kick off the
/// background watcher on `static_dir`. The `/` and `/index.html`
/// routes take precedence over the static fallback, so browsers
/// requesting the page get the injected version; all other asset
/// paths fall through to `ServeDir` unchanged.
pub fn wire(router: Router, static_dir: &Path) -> Router {
    let (tx, _rx) = broadcast::channel::<()>(16);

    // The watcher needs the dir to exist. If the UI hasn't been built
    // yet, create it empty so the first `nsh package` run fires events
    // we can forward. Failing here would disable live-reload entirely.
    if let Err(e) = std::fs::create_dir_all(static_dir) {
        tracing::warn!(?static_dir, error = %e, "could not create static dir for watcher");
    }

    spawn_watcher(static_dir.to_path_buf(), tx.clone());
    tracing::info!("live-reload enabled");

    let state = LiveReload {
        tx,
        static_dir: static_dir.to_path_buf(),
    };

    // Build the live-reload routes as a Router<LiveReload>, call
    // `.with_state(state)` to seal them (yielding a Router<()>), then
    // merge into the caller's stateless router. Doing it this way
    // keeps the API router's own state (`AppState`) untouched.
    let live = Router::new()
        .route("/", get(index_handler))
        .route("/index.html", get(index_handler))
        .route("/__live_reload", get(sse_handler))
        .route("/__live_reload.js", get(client_handler))
        .with_state(state);

    router.merge(live)
}

/// Starts the `notify` watcher in a blocking task, bridges its raw
/// events into an unbounded async channel, and runs a debounce loop
/// that broadcasts one reload per quiet window.
fn spawn_watcher(static_dir: PathBuf, tx: broadcast::Sender<()>) {
    let (raw_tx, mut raw_rx) = mpsc::unbounded_channel::<()>();
    let watcher_dir = static_dir.clone();

    // notify's recommended watcher is sync; keep it alive on a blocking
    // thread for the whole process. The `Watcher` must stay in scope,
    // otherwise it stops delivering events.
    std::thread::Builder::new()
        .name("anytrack-live-reload-watcher".into())
        .spawn(move || {
            let (ev_tx, ev_rx) = std::sync::mpsc::channel();
            let mut watcher = match notify::recommended_watcher(ev_tx) {
                Ok(w) => w,
                Err(e) => {
                    tracing::warn!(error = %e, "could not create file watcher; live-reload disabled");
                    return;
                }
            };
            if let Err(e) = watcher.watch(&watcher_dir, RecursiveMode::Recursive) {
                tracing::warn!(?watcher_dir, error = %e, "could not watch static dir; live-reload disabled");
                return;
            }
            tracing::info!(?watcher_dir, "live-reload watching");
            for res in ev_rx {
                let Ok(event) = res else { continue };
                // Metadata-only or access events (atime bumps, open/close
                // on some platforms) aren't useful. Keep real content
                // changes: create, modify, remove, rename.
                if !matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                ) {
                    continue;
                }
                if raw_tx.send(()).is_err() {
                    break;
                }
            }
        })
        .expect("spawn live-reload watcher thread");

    // Debounce loop: collect events into a quiet window, then fan out
    // one reload. Lives on the tokio runtime because its sleep is async
    // and it feeds a `broadcast::Sender` consumed by SSE handlers.
    let watched_dir = static_dir;
    tokio::spawn(async move {
        while let Some(()) = raw_rx.recv().await {
            // Drain any events that arrive during the quiet window.
            loop {
                match tokio::time::timeout(DEBOUNCE, raw_rx.recv()).await {
                    Ok(Some(())) => continue,
                    Ok(None) => return,
                    Err(_) => break, // DEBOUNCE elapsed with no new event
                }
            }
            // `nsh package` wipes the output dir first and then rewrites
            // it ~10s later — a quiet window can land in that gap and
            // leave `index.html` missing. Hold the reload until the entry
            // file is actually present; the next write event re-enters
            // this loop, so no race, no manual retry.
            let entry = watched_dir.join(ENTRY_FILE);
            if !tokio::fs::try_exists(&entry).await.unwrap_or(false) {
                tracing::debug!(
                    "live-reload: quiet window but {ENTRY_FILE} missing; waiting for the next write"
                );
                continue;
            }
            let subscribers = tx.receiver_count();
            if subscribers == 0 {
                tracing::debug!("live-reload: change detected, no subscribers");
                continue;
            }
            tracing::info!("live-reload: reloading {subscribers} tab(s)");
            let _ = tx.send(());
        }
    });
}

/// Serves `index.html` with the live-reload `<script>` tag injected
/// right before `</body>`, and marks it `Cache-Control: no-cache` so
/// the browser revalidates on every reload. When the file isn't on
/// disk yet (first boot, or the brief mid-rebuild gap after
/// `nsh package` has wiped the output) we serve a tiny "Rebuilding…"
/// page that itself carries the live-reload client, so the next
/// reload event replaces it with the real page.
async fn index_handler(State(state): State<LiveReload>) -> Response {
    let path = state.static_dir.join(ENTRY_FILE);
    let body = match tokio::fs::read_to_string(&path).await {
        Ok(b) => splice_reload_client(b),
        Err(e) => {
            tracing::debug!(?path, error = %e, "live-reload: serving rebuilding placeholder");
            REBUILDING_HTML.to_string()
        }
    };
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-cache, must-revalidate"),
            ),
        ],
        body,
    )
        .into_response()
}

/// Splices the reload client script tag into `body` right before the
/// first `</body>` from the end, or tacks it on the end if there isn't
/// one. Idempotent: an already-spliced body is returned unchanged.
fn splice_reload_client(body: String) -> String {
    if body.contains(INJECT_TAG) {
        return body;
    }
    if let Some(idx) = body.rfind("</body>") {
        let mut out = String::with_capacity(body.len() + INJECT_TAG.len());
        out.push_str(&body[..idx]);
        out.push_str(INJECT_TAG);
        out.push_str(&body[idx..]);
        out
    } else {
        let mut out = body;
        out.push_str(INJECT_TAG);
        out
    }
}

/// Serves the inline client script.
async fn client_handler() -> Response {
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/javascript; charset=utf-8"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-store"),
            ),
        ],
        CLIENT_JS,
    )
        .into_response()
}

/// Open SSE connection. One event per debounced change; `reload` is
/// the only event name the client listens for.
async fn sse_handler(
    State(state): State<LiveReload>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.tx.subscribe();
    // BroadcastStream yields `Result<T, BroadcastStreamRecvError>`; a
    // lagged receiver turns into an `Err` we silently ignore — one
    // dropped tick just means the next change still fires a reload.
    let stream = BroadcastStream::new(rx).filter_map(|res| match res {
        Ok(()) => Some(Ok(Event::default().event("reload").data("1"))),
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
