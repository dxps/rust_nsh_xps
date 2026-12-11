//! Dev-only reverse proxy to an `nsh run` session, compiled in behind
//! the `dev-proxy` feature.
//!
//! The architecture:
//!
//! - `nsh run anytrack --target web` runs on its own HTTP port (8790
//!   by default) and does fast, incremental wasm rebuilds plus its own
//!   WebSocket-based hot-reload.
//! - This backend binary stays on `--port` and serves `/api/*` directly
//!   from SQLite. Everything else is forwarded to the nsh dev server.
//!
//! The upshot: the browser sees one origin (so the same-origin `/api/`
//! URLs still work), the frontend bundle comes with nsh's hot-reload
//! intact, and incremental rebuilds stay in the ~3-second range nsh is
//! designed for. None of this code or its deps appear in a production
//! build — the feature is off by default.
//!
//! The crate used here, `axum-reverse-proxy`, handles the tricky bits
//! (hop-by-hop header stripping, `X-Forwarded-*`, WebSocket upgrades,
//! trailers). We only add one tower `map_request` layer on top: nsh
//! enforces a same-origin check on its WebSocket handshake, so we
//! rewrite the browser's `Origin` header to match the upstream's.

use axum::{
    Router,
    body::Body,
    http::{Request, Uri, header::ORIGIN},
};
use axum_reverse_proxy::ReverseProxy;
use tower::ServiceBuilder;

/// Attach the reverse proxy to `router`. Everything that doesn't match
/// a more specific route (notably `/api/*`) is forwarded to
/// `upstream`.
///
/// Call this AFTER the API routes are mounted — axum's router picks
/// the most specific match regardless of insertion order, but the
/// mental model is "API first, then catch-all proxy".
pub fn wire(router: Router, upstream: &str) -> Router {
    let upstream_origin = match upstream.parse::<Uri>() {
        Ok(uri) => format!(
            "{}://{}",
            uri.scheme_str().unwrap_or("http"),
            uri.authority().map(|a| a.as_str()).unwrap_or("")
        ),
        Err(_) => upstream.to_string(),
    };
    let proxy = ReverseProxy::new("/", upstream);
    let proxy_router: Router = proxy.into();

    // Rewrite the browser's Origin header to the upstream's origin so
    // nsh's same-origin WebSocket check accepts the handshake. Without
    // this, `ws://127.0.0.1:<backend>/ws` comes in with
    // `Origin: http://127.0.0.1:<backend>`, nsh sees that !=
    // `http://127.0.0.1:<upstream>`, and answers 403. Same reasoning
    // for plain HTTP requests — harmless to rewrite them too.
    let proxy_router = proxy_router.layer(
        ServiceBuilder::new().map_request(move |mut req: Request<Body>| {
            if let Ok(value) = upstream_origin.parse() {
                req.headers_mut().insert(ORIGIN, value);
            }
            req
        }),
    );

    tracing::info!(upstream, "dev-proxy enabled (forwarding non-/api/* here)");
    router.merge(proxy_router)
}
