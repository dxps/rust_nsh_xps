//! Browser glue for talking to the `anytrack-server` backend.
//!
//! One HTTP endpoint pair, `GET /api/state` and `PUT /api/state`. The
//! shape on the wire is [`anytrack_core::Snapshot`], the same type the
//! JSON import/export uses, so the two features share one data format.
//!
//! The backend base URL is computed from `window.location`:
//!
//! - When the page is served by the backend itself (same origin), we
//!   use the current origin and the API lives at `/api/state`.
//! - Any other origin (an `nsh run` dev session on :8790, :8791, …, or
//!   even `file://`) is assumed to be a dev setup where the backend
//!   runs separately on `:8080`; we redirect there. CORS is permissive
//!   on that server so the browser lets it through.

#![cfg(target_arch = "wasm32")]

use anytrack_core::Snapshot;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Request, RequestInit, RequestMode, Response};

/// Port the `anytrack-server` binary listens on by default. Any origin
/// whose port isn't this one is treated as "served elsewhere" (nsh run
/// on 8790/8791/…, a packaged preview, file://) and gets its API
/// requests redirected here.
const BACKEND_DEV_PORT: &str = "8080";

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

/// Computes the absolute URL for an API `path`, redirecting the `nsh
/// run` dev port to the backend's dev port. Returns `None` off-browser
/// (should never happen in practice) or when the origin is opaque.
fn api_url(path: &str) -> Option<String> {
    let window = web_sys::window()?;
    let location = window.location();
    let protocol = location.protocol().ok()?;
    let hostname = location.hostname().ok()?;
    let port = location.port().ok()?;
    let effective_port = if port.is_empty() || port == BACKEND_DEV_PORT {
        port
    } else {
        BACKEND_DEV_PORT.to_string()
    };
    let authority = if effective_port.is_empty() {
        hostname
    } else {
        format!("{hostname}:{effective_port}")
    };
    Some(format!("{protocol}//{authority}{path}"))
}
