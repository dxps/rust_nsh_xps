//! Browser glue for Import/Export: trigger a file download by creating
//! a Blob URL and clicking a synthetic `<a download>`, and take an
//! uploaded file through NSH's cross-platform file picker.
//!
//! NSH ships `pick_files` for uploads (lowered to `<input type=file>` on
//! the web target) but has no cross-platform "save as" primitive; here
//! we use `web-sys` directly, which is why this module is `wasm32`-only.
//! On non-wasm targets the module compiles with no items, so UI handlers
//! can `#[cfg(target_arch = "wasm32")]`-gate their calls.

#![cfg(target_arch = "wasm32")]

use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

/// Prompt the browser to save `body` as a file named `filename` with the
/// given `mime`. The call is best-effort: on failure (e.g. a quota or
/// pop-up block) it logs and silently returns — a timeline where a user
/// clicks Export, nothing downloads, and no diagnosis appears is worse
/// than a line in the dev console.
pub fn download_text(filename: &str, mime: &str, body: &str) {
    if let Err(e) = try_download_text(filename, mime, body) {
        log::error!("download_text({filename}) failed: {e:?}");
    }
}

fn try_download_text(filename: &str, mime: &str, body: &str) -> Result<(), JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("no document"))?;

    let array = js_sys::Array::new();
    array.push(&JsValue::from_str(body));
    let options = BlobPropertyBag::new();
    options.set_type(mime);
    let blob = Blob::new_with_str_sequence_and_options(&array, &options)?;
    let url = Url::create_object_url_with_blob(&blob)?;

    let anchor = document
        .create_element("a")?
        .dyn_into::<HtmlAnchorElement>()?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    // Historically some browsers (Firefox) required the anchor to be in
    // the DOM for `download` to fire; we attach and remove it right away
    // rather than relying on current behaviour.
    let _ = anchor.set_attribute("style", "display:none");
    let body_el = document
        .body()
        .ok_or_else(|| JsValue::from_str("no body"))?;
    body_el.append_child(&anchor)?;
    anchor.click();
    body_el.remove_child(&anchor)?;
    // Firefox needs the object URL alive until the browser starts the
    // download, so release it on the next frame rather than immediately.
    let url_for_revoke = url.clone();
    let closure = wasm_bindgen::closure::Closure::once_into_js(move || {
        let _ = Url::revoke_object_url(&url_for_revoke);
    });
    window
        .set_timeout_with_callback_and_timeout_and_arguments_0(
            closure.as_ref().unchecked_ref(),
            0,
        )
        .map(|_| ())
}
