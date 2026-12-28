//! The files of the browser version, and that the API stays as it was.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

#[tokio::test]
async fn serves_the_page_with_its_protections_or_not_at_all() {
    let dir = std::env::temp_dir().join(format!("pim-web-{}", uuid::Uuid::now_v7()));
    let web = dir.join("web");
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(web.join("index.html"), "<p>hi").unwrap();
    std::fs::write(web.join("a.wasm"), "plain").unwrap();
    std::fs::write(web.join("a.wasm.gz"), "zipped").unwrap();
    std::fs::write(dir.join("secret.html"), "no").unwrap();
    let api = || pim_server::api::router(pim_server::db::Store::open(&dir.join("data")).unwrap());
    let app = pim_server::web::add(api(), web.to_str().unwrap());
    let get = |app: axum::Router, path: &'static str, h: &'static str, v: String| async move {
        let r = app.oneshot(Request::get(path).header(h, v).body(Body::empty()).unwrap()).await.unwrap();
        let (p, b) = r.into_parts();
        (p.status, p.headers, String::from_utf8(b.collect().await.unwrap().to_bytes().to_vec()).unwrap())
    };

    let (s, h, b) = get(app.clone(), "/", "x", "y".into()).await;
    assert_eq!((s, b.as_str()), (StatusCode::OK, "<p>hi"));
    let policy = h["content-security-policy"].to_str().unwrap();
    assert!(policy.starts_with("default-src 'none'") && policy.contains("connect-src 'self'") && !policy.contains("unsafe-inline"));
    assert_eq!(h["x-frame-options"], "DENY");
    let (s, _, b) = get(app.clone(), "/", "if-none-match", h["etag"].to_str().unwrap().into()).await;
    assert_eq!((s, b.as_str()), (StatusCode::NOT_MODIFIED, ""));

    let (_, h, b) = get(app.clone(), "/a.wasm", "accept-encoding", "br, gzip".into()).await;
    assert_eq!((b.as_str(), h["content-encoding"].to_str().unwrap()), ("zipped", "gzip"));
    assert_eq!(get(app.clone(), "/a.wasm", "x", "y".into()).await.2, "plain");

    for p in ["/a.wasm.gz", "/nothing.html", "/..%2Fsecret.html", "/../secret.html"] {
        assert_eq!(get(app.clone(), p, "x", "y".into()).await.0, StatusCode::NOT_FOUND, "{p}");
    }
    assert_eq!(get(app.clone(), "/healthz", "x", "y".into()).await.2, "ok");
    assert_eq!(get(app, "/v1/devices", "x", "y".into()).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get(pim_server::web::add(api(), "off"), "/", "x", "y".into()).await.0, StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(dir).unwrap();
}
