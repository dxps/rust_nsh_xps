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
    http::{HeaderValue, StatusCode, header},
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
            if let Err(e) = watcher.watch(&static_dir, RecursiveMode::Recursive) {
                tracing::warn!(?static_dir, error = %e, "could not watch static dir; live-reload disabled");
                return;
            }
            tracing::info!(?static_dir, "live-reload watching");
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
/// the browser revalidates on every reload.
async fn index_handler(State(state): State<LiveReload>) -> Response {
    let path = state.static_dir.join("index.html");
    let body = match tokio::fs::read_to_string(&path).await {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::NOT_FOUND,
                format!("index.html at {:?}: {e}", path),
            )
                .into_response();
        }
    };
    let with_inject = if body.contains(INJECT_TAG) {
        body
    } else if let Some(idx) = body.rfind("</body>") {
        let mut out = String::with_capacity(body.len() + INJECT_TAG.len());
        out.push_str(&body[..idx]);
        out.push_str(INJECT_TAG);
        out.push_str(&body[idx..]);
        out
    } else {
        // No </body> — tack the tag on the end. Browsers forgive this.
        let mut out = body;
        out.push_str(INJECT_TAG);
        out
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
        with_inject,
    )
        .into_response()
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
