//! Browser glue for talking to the `anytrack-server` backend.
//!
//! One HTTP endpoint pair, `GET /api/state` and `PUT /api/state`. The
//! shape on the wire is [`anytrack_core::Snapshot`], the same type the
//! JSON import/export uses, so the two features share one data format.
//!
//! The backend is assumed to be the same origin that served the page —
//! the recommended dev loop runs `anytrack-server` as the only HTTP
//! server and lets it serve both `/api/*` and the UI bundle. If you
//! instead serve the UI from somewhere else (an `nsh run` dev session
//! on :8790, `file://`, a static CDN during a preview), that origin
//! won't have an API to answer and the app stays in local-only mode
//! on localStorage — nothing is lost, but changes don't sync until
//! you reload the page from the backend's URL.

#![cfg(target_arch = "wasm32")]

use anytrack_core::Snapshot;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Request, RequestInit, RequestMode, Response};

/// Outcome of the boot-time `GET /api/state`. The caller uses it to
/// decide whether to overwrite the local (seeded or localStorage) state
/// and whether to start PUT-ing changes.
pub enum LoadOutcome {
    /// The backend answered with a snapshot that has data.
    Loaded(Snapshot),
    /// The backend answered but its database is empty — treat this
    /// as "backend is up, bootstrap it with our local state".
    EmptyBackend,
    /// The backend did not answer (no server, CORS blocked, network
    /// error, 5xx). The UI stays in local-only mode.
    Unavailable,
}

/// Fetch the current snapshot from the backend.
pub async fn get_state() -> LoadOutcome {
    let url = match api_url("/api/state") {
        Some(u) => u,
        None => return LoadOutcome::Unavailable,
    };
    let opts = RequestInit::new();
    opts.set_method("GET");
    opts.set_mode(RequestMode::Cors);
    let request = match Request::new_with_str_and_init(&url, &opts) {
        Ok(r) => r,
        Err(_) => return LoadOutcome::Unavailable,
    };
    let window = match web_sys::window() {
        Some(w) => w,
        None => return LoadOutcome::Unavailable,
    };
    let response = match JsFuture::from(window.fetch_with_request(&request)).await {
        Ok(v) => v,
        Err(_) => return LoadOutcome::Unavailable,
    };
    let response: Response = match response.dyn_into() {
        Ok(r) => r,
        Err(_) => return LoadOutcome::Unavailable,
    };
    if !response.ok() {
        return LoadOutcome::Unavailable;
    }
    let text = match response.text() {
        Ok(p) => p,
        Err(_) => return LoadOutcome::Unavailable,
    };
    let text = match JsFuture::from(text).await {
        Ok(v) => v,
        Err(_) => return LoadOutcome::Unavailable,
    };
    let body = match text.as_string() {
        Some(s) => s,
        None => return LoadOutcome::Unavailable,
    };
    match serde_json::from_str::<Snapshot>(&body) {
        Ok(s) if s.categories.is_empty() && s.entries.is_empty() => LoadOutcome::EmptyBackend,
        Ok(s) => LoadOutcome::Loaded(s),
        Err(e) => {
            log::warn!("backend returned malformed snapshot: {e}");
            LoadOutcome::Unavailable
        }
    }
}

/// Push `snapshot` to the backend as a replace-all. Best-effort; the
/// UI keeps working if this fails.
pub async fn put_state(snapshot: Snapshot) -> Result<(), String> {
    let url = api_url("/api/state").ok_or("no window / origin")?;
    let body = serde_json::to_string(&snapshot).map_err(|e| e.to_string())?;
    let opts = RequestInit::new();
    opts.set_method("PUT");
    opts.set_mode(RequestMode::Cors);
    opts.set_body(&JsValue::from_str(&body));
    let request =
        Request::new_with_str_and_init(&url, &opts).map_err(|e| format!("{e:?}"))?;
    request
        .headers()
        .set("content-type", "application/json")
        .map_err(|e| format!("{e:?}"))?;
    let window = web_sys::window().ok_or("no window")?;
    let response = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|e| format!("{e:?}"))?;
    let response: Response = response.dyn_into().map_err(|e| format!("{e:?}"))?;
    if !response.ok() {
        return Err(format!("backend PUT {}: {}", response.status(), url));
    }
    Ok(())
}

/// Absolute URL of an API `path` on the page's own origin. `location.origin`
/// already joins protocol, host and port (with no trailing slash), so we
/// just concatenate the path. Returns `None` off-browser or when the
/// origin is opaque (e.g. `file://` with `null` origin).
fn api_url(path: &str) -> Option<String> {
    let origin = web_sys::window()?.location().origin().ok()?;
    if origin == "null" {
        return None;
    }
    Some(format!("{origin}{path}"))
}
