//! Serves the browser version (`apps/web`): a handful of files, read once at
//! the start. They hold no data; the page signs in like any other device and
//! decrypts in the browser.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

/// Only our own files run, and the page can talk to nobody but this server.
const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'; \
    style-src 'self'; img-src 'self' blob:; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

struct File {
    body: Bytes,
    /// Compressed when it was built.
    gzip: Option<Bytes>,
    kind: &'static str,
    tag: HeaderValue,
}

type Files = Arc<HashMap<String, File>>;

fn kind(name: &str) -> Option<&'static str> {
    Some(match name.rsplit('.').next()? {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "webmanifest" => "application/manifest+json",
        _ => return None,
    })
}

fn load(dir: &Path) -> std::io::Result<HashMap<String, File>> {
    let mut out = HashMap::new();
    for e in std::fs::read_dir(dir)? {
        let path = e?.path();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let Some(kind) = kind(&name).filter(|_| path.is_file()) else { continue };
        let body = Bytes::from(std::fs::read(&path)?);
        let gzip = std::fs::read(dir.join(format!("{name}.gz"))).ok().map(Bytes::from);
        let tag = HeaderValue::from_str(&format!("\"{}\"", &blake3::hash(&body).to_hex()[..32])).expect("hex");
        out.insert(name, File { body, gzip, kind, tag });
    }
    Ok(out)
}

/// Adds the browser version from `dir` to the server. "off", or no such
/// folder: without it.
pub fn add(api: Router, dir: &str) -> Router {
    if dir == "off" {
        eprintln!("pim-server: the browser version is switched off");
        return api;
    }
    match load(Path::new(dir)) {
        Ok(files) if files.contains_key("index.html") => {
            eprintln!("pim-server: serving the browser version from {dir}");
            api.merge(Router::new().route("/", get(send)).route("/{file}", get(send)).with_state(Arc::new(files)))
        }
        _ => {
            eprintln!("pim-server: no browser version in {dir}");
            api
        }
    }
}

async fn send(State(files): State<Files>, uri: Uri, req: HeaderMap) -> Response {
    let name = match uri.path().trim_start_matches('/') {
        "" => "index.html",
        n => n,
    };
    let Some(f) = files.get(name) else { return StatusCode::NOT_FOUND.into_response() };
    let mut h = HeaderMap::new();
    let mut set = |k, v: &'static str| h.insert(k, HeaderValue::from_static(v));
    set(header::CONTENT_TYPE, f.kind);
    set(header::CONTENT_SECURITY_POLICY, POLICY);
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::X_FRAME_OPTIONS, "DENY");
    set(header::REFERRER_POLICY, "no-referrer");
    set(header::HeaderName::from_static("cross-origin-opener-policy"), "same-origin");
    set(header::HeaderName::from_static("cross-origin-resource-policy"), "same-origin");
    // Always asks whether there is a newer one.
    set(header::CACHE_CONTROL, "no-cache");
    set(header::VARY, "accept-encoding");
    h.insert(header::ETAG, f.tag.clone());
    if req.get(header::IF_NONE_MATCH) == Some(&f.tag) {
        return (StatusCode::NOT_MODIFIED, h).into_response();
    }
    let zipped = req.get(header::ACCEPT_ENCODING).and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|e| e.trim() == "gzip"));
    if let Some(gz) = f.gzip.as_ref().filter(|_| zipped) {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
        return (h, gz.clone()).into_response();
    }
    (h, f.body.clone()).into_response()
}
