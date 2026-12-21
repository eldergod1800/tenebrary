//! HTTP API (v1). Every route except sign-in needs `Authorization: Bearer <token>`.
//!
//! ```text
//! GET  /healthz                         "ok"
//! GET  /v1/kdf?account=NAME             the account's Argon2id settings (JSON)
//! POST /v1/register                     {account, invite, kdf, auth_key} → {token}
//! POST /v1/login                        {account, auth_key} → {token}
//! POST /v1/logout
//! POST /v1/auth                         {kdf, auth_key}   (password changed)
//! GET  /v1/header, PUT /v1/header       the vault header (bytes)
//! GET  /v1/devices                      ["<uuid>", …]
//! GET  /v1/log/{device}?after=N&limit=M {records: [{seq, data (base64)}]}
//! PUT  /v1/log/{device}/{seq}           201, or 409 if the number is taken
//! HEAD|GET|PUT /v1/blobs/{name}
//! ```

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Path, Query, State};
use axum::http::{header, request::Parts, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::db::{valid_blob_name, valid_name, DbError, Store};

const MAX_BODY: usize = 64 << 20;
const MAX_RECORD: usize = 16 << 20;
const MAX_HEADER: usize = 1 << 20;

pub fn router(store: Store) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/kdf", get(kdf))
        .route("/v1/register", post(register))
        .route("/v1/login", post(login))
        .route("/v1/logout", post(logout))
        .route("/v1/auth", post(set_auth))
        .route("/v1/header", get(get_header).put(put_header))
        .route("/v1/devices", get(devices))
        .route("/v1/log/{device}", get(read_log))
        .route("/v1/log/{device}/{seq}", put(append))
        .route("/v1/blobs/{name}", get(get_blob).head(head_blob).put(put_blob))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(store)
}

pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<DbError> for ApiError {
    fn from(e: DbError) -> Self {
        eprintln!("pim-server: {e}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "server error".into())
    }
}

fn bad(msg: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg.into())
}

fn unauthorized() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED, "sign in again".into())
}

type ApiResult<T> = Result<T, ApiError>;

/// The signed-in account, from the bearer token.
pub struct Account {
    id: i64,
    token: String,
}

impl FromRequestParts<Store> for Account {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, store: &Store) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|t| t.len() == 64)
            .ok_or_else(unauthorized)?
            .to_string();
        let id = store.session(&token)?.ok_or_else(unauthorized)?;
        Ok(Account { id, token })
    }
}

fn decode_key(hex: &str) -> ApiResult<Vec<u8>> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("auth_key must be 32 bytes in hex"));
    }
    Ok((0..32).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect())
}

/// Accepts only sane Argon2id settings (the client chose them).
fn check_kdf(kdf: &serde_json::Value) -> ApiResult<String> {
    let n = |k: &str| kdf.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
    let salt = kdf.get("salt").and_then(|v| v.as_str()).unwrap_or("");
    if n("m_kib") < 19 * 1024 || n("m_kib") > 4 << 20 || !(1..=64).contains(&n("t")) || !(1..=16).contains(&n("p")) || !(16..=128).contains(&salt.len()) {
        return Err(bad("unacceptable kdf settings"));
    }
    Ok(kdf.to_string())
}

#[derive(Deserialize)]
struct KdfQuery {
    account: String,
}

async fn kdf(State(s): State<Store>, Query(q): Query<KdfQuery>) -> ApiResult<Response> {
    if !valid_name(&q.account) {
        return Err(bad("bad account name"));
    }
    Ok(([(header::CONTENT_TYPE, "application/json")], s.kdf_for(&q.account)?).into_response())
}

#[derive(Deserialize)]
struct RegisterBody {
    account: String,
    invite: String,
    kdf: serde_json::Value,
    auth_key: String,
}

async fn register(State(s): State<Store>, Json(b): Json<RegisterBody>) -> ApiResult<Json<serde_json::Value>> {
    if !valid_name(&b.account) {
        return Err(bad("bad account name"));
    }
    let kdf = check_kdf(&b.kdf)?;
    let key = decode_key(&b.auth_key)?;
    match s.register(&b.account, &b.invite, &kdf, &key)? {
        Some(token) => Ok(Json(json!({ "token": token }))),
        None => {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            Err(ApiError(StatusCode::FORBIDDEN, "invite code not valid for this account".into()))
        }
    }
}

#[derive(Deserialize)]
struct LoginBody {
    account: String,
    auth_key: String,
}

async fn login(State(s): State<Store>, Json(b): Json<LoginBody>) -> ApiResult<Json<serde_json::Value>> {
    let key = decode_key(&b.auth_key)?;
    match valid_name(&b.account).then(|| s.login(&b.account, &key)).transpose()?.flatten() {
        Some(token) => Ok(Json(json!({ "token": token }))),
        None => {
            // Slows down online guessing.
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            Err(ApiError(StatusCode::UNAUTHORIZED, "wrong account or password".into()))
        }
    }
}

async fn logout(State(s): State<Store>, a: Account) -> ApiResult<StatusCode> {
    s.logout(&a.token)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AuthBody {
    kdf: serde_json::Value,
    auth_key: String,
}

async fn set_auth(State(s): State<Store>, a: Account, Json(b): Json<AuthBody>) -> ApiResult<StatusCode> {
    let kdf = check_kdf(&b.kdf)?;
    s.set_auth(a.id, &kdf, &decode_key(&b.auth_key)?)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_header(State(s): State<Store>, a: Account) -> ApiResult<Response> {
    match s.header(a.id)? {
        Some(h) => Ok(([(header::CONTENT_TYPE, "application/octet-stream")], h).into_response()),
        None => Ok(StatusCode::NOT_FOUND.into_response()),
    }
}

fn vault_id_of(bytes: &[u8]) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(bytes).ok()?.get("vault_id")?.as_str().map(str::to_string)
}

async fn put_header(State(s): State<Store>, a: Account, body: Bytes) -> ApiResult<StatusCode> {
    if body.len() > MAX_HEADER {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "header too large".into()));
    }
    let new_id = vault_id_of(&body).ok_or_else(|| bad("not a vault header"))?;
    if let Some(old) = s.header(a.id)? {
        if vault_id_of(&old).as_deref() != Some(new_id.as_str()) {
            return Err(ApiError(StatusCode::CONFLICT, "this account holds a different vault".into()));
        }
    }
    s.set_header(a.id, &body)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn devices(State(s): State<Store>, a: Account) -> ApiResult<Json<Vec<Uuid>>> {
    Ok(Json(s.devices(a.id)?))
}

#[derive(Deserialize)]
struct LogQuery {
    #[serde(default)]
    after: u64,
    limit: Option<usize>,
}

async fn read_log(State(s): State<Store>, a: Account, Path(device): Path<Uuid>, Query(q): Query<LogQuery>) -> ApiResult<Json<serde_json::Value>> {
    let limit = q.limit.unwrap_or(500).clamp(1, 1000);
    let b64 = base64::engine::general_purpose::STANDARD;
    let records: Vec<_> = s
        .read_log(a.id, device, q.after, limit)?
        .into_iter()
        .map(|(seq, data)| json!({ "seq": seq, "data": b64.encode(data) }))
        .collect();
    Ok(Json(json!({ "records": records })))
}

async fn append(State(s): State<Store>, a: Account, Path((device, seq)): Path<(Uuid, u64)>, body: Bytes) -> ApiResult<StatusCode> {
    if seq == 0 || seq > i64::MAX as u64 {
        return Err(bad("bad record number"));
    }
    if body.is_empty() || body.len() > MAX_RECORD {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "record too large".into()));
    }
    if s.append(a.id, device, seq, &body)? {
        Ok(StatusCode::CREATED)
    } else {
        Ok(StatusCode::CONFLICT)
    }
}

fn blob_name(name: &str) -> ApiResult<&str> {
    if valid_blob_name(name) {
        Ok(name)
    } else {
        Err(bad("bad attachment name"))
    }
}

async fn head_blob(State(s): State<Store>, a: Account, Path(name): Path<String>) -> ApiResult<StatusCode> {
    Ok(if s.has_blob(a.id, blob_name(&name)?)? { StatusCode::OK } else { StatusCode::NOT_FOUND })
}

async fn get_blob(State(s): State<Store>, a: Account, Path(name): Path<String>) -> ApiResult<Response> {
    match s.get_blob(a.id, blob_name(&name)?)? {
        Some(b) => Ok(([(header::CONTENT_TYPE, "application/octet-stream")], b).into_response()),
        None => Ok(StatusCode::NOT_FOUND.into_response()),
    }
}

async fn put_blob(State(s): State<Store>, a: Account, Path(name): Path<String>, body: Bytes) -> ApiResult<StatusCode> {
    if body.is_empty() {
        return Err(bad("empty attachment"));
    }
    s.put_blob(a.id, blob_name(&name)?, &body)?;
    Ok(StatusCode::CREATED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn store() -> Store {
        let d = std::env::temp_dir().join(format!("pim-server-test-{}", Uuid::now_v7()));
        Store::open(&d).unwrap()
    }

    async fn call(app: &Router, method: &str, uri: &str, token: Option<&str>, body: Vec<u8>) -> (StatusCode, Vec<u8>) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        if body.first() == Some(&b'{') {
            req = req.header(header::CONTENT_TYPE, "application/json");
        }
        let res = app.clone().oneshot(req.body(Body::from(body)).unwrap()).await.unwrap();
        let status = res.status();
        (status, res.into_body().collect().await.unwrap().to_bytes().to_vec())
    }

    fn token_of(body: &[u8]) -> String {
        serde_json::from_slice::<serde_json::Value>(body).unwrap()["token"].as_str().unwrap().to_string()
    }

    const KDF: &str = r#"{"m_kib":65536,"t":3,"p":1,"salt":"00112233445566778899aabbccddeeff"}"#;

    #[tokio::test]
    async fn full_flow() {
        let s = store();
        let app = router(s.clone());
        let key = "ab".repeat(32);

        // Can't register without a valid invite.
        let body = format!(r#"{{"account":"me","invite":"NOPE-NOPE","kdf":{KDF},"auth_key":"{key}"}}"#);
        assert_eq!(call(&app, "POST", "/v1/register", None, body.into_bytes()).await.0, StatusCode::FORBIDDEN);
        let code = s.invite("me").unwrap();
        // Lower-case and without dashes is accepted too.
        let typed = code.replace('-', "").to_lowercase();
        let body = format!(r#"{{"account":"me","invite":"{typed}","kdf":{KDF},"auth_key":"{key}"}}"#);
        let (st, b) = call(&app, "POST", "/v1/register", None, body.clone().into_bytes()).await;
        assert_eq!(st, StatusCode::OK);
        let token = token_of(&b);
        // The invite works once.
        assert_eq!(call(&app, "POST", "/v1/register", None, body.into_bytes()).await.0, StatusCode::FORBIDDEN);

        // KDF settings before sign-in; unknown accounts get stable fake ones.
        let (_, b) = call(&app, "GET", "/v1/kdf?account=me", None, vec![]).await;
        assert!(String::from_utf8(b).unwrap().contains("00112233"));
        let (_, f1) = call(&app, "GET", "/v1/kdf?account=ghost", None, vec![]).await;
        let (_, f2) = call(&app, "GET", "/v1/kdf?account=ghost", None, vec![]).await;
        assert_eq!(f1, f2);

        // Sign in: wrong key refused, right key gives a new token.
        let bad_login = format!(r#"{{"account":"me","auth_key":"{}"}}"#, "cd".repeat(32));
        assert_eq!(call(&app, "POST", "/v1/login", None, bad_login.into_bytes()).await.0, StatusCode::UNAUTHORIZED);
        let good = format!(r#"{{"account":"me","auth_key":"{key}"}}"#);
        let (st, b) = call(&app, "POST", "/v1/login", None, good.into_bytes()).await;
        assert_eq!(st, StatusCode::OK);
        let token2 = token_of(&b);
        assert_ne!(token, token2);

        // Everything else needs a token.
        assert_eq!(call(&app, "GET", "/v1/devices", None, vec![]).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, "GET", "/v1/devices", Some(&"0".repeat(64)), vec![]).await.0, StatusCode::UNAUTHORIZED);

        // Header: stored; another vault's header refused.
        assert_eq!(call(&app, "GET", "/v1/header", Some(&token), vec![]).await.0, StatusCode::NOT_FOUND);
        let h = br#"{"format":1,"vault_id":"v-1","master":{}}"#.to_vec();
        assert_eq!(call(&app, "PUT", "/v1/header", Some(&token), h.clone()).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, "GET", "/v1/header", Some(&token2), vec![]).await.1, h);
        let other = br#"{"format":1,"vault_id":"v-2","master":{}}"#.to_vec();
        assert_eq!(call(&app, "PUT", "/v1/header", Some(&token), other).await.0, StatusCode::CONFLICT);

        // Records: append-only, numbered.
        let dev = Uuid::now_v7();
        assert_eq!(call(&app, "PUT", &format!("/v1/log/{dev}/1"), Some(&token), b"r1".to_vec()).await.0, StatusCode::CREATED);
        assert_eq!(call(&app, "PUT", &format!("/v1/log/{dev}/2"), Some(&token), b"r2".to_vec()).await.0, StatusCode::CREATED);
        assert_eq!(call(&app, "PUT", &format!("/v1/log/{dev}/2"), Some(&token), b"XX".to_vec()).await.0, StatusCode::CONFLICT);
        let (_, b) = call(&app, "GET", &format!("/v1/log/{dev}?after=1"), Some(&token), vec![]).await;
        let v: serde_json::Value = serde_json::from_slice(&b).unwrap();
        assert_eq!(v["records"][0]["seq"], 2);
        assert_eq!(v["records"][0]["data"], "cjI="); // "r2", not overwritten
        let (_, b) = call(&app, "GET", "/v1/devices", Some(&token), vec![]).await;
        assert_eq!(serde_json::from_slice::<Vec<Uuid>>(&b).unwrap(), [dev]);

        // Attachments.
        let name = "0123456789abcdef0123456789abcdef";
        assert_eq!(call(&app, "HEAD", &format!("/v1/blobs/{name}"), Some(&token), vec![]).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, "PUT", &format!("/v1/blobs/{name}"), Some(&token), b"bytes".to_vec()).await.0, StatusCode::CREATED);
        assert_eq!(call(&app, "HEAD", &format!("/v1/blobs/{name}"), Some(&token), vec![]).await.0, StatusCode::OK);
        assert_eq!(call(&app, "GET", &format!("/v1/blobs/{name}"), Some(&token), vec![]).await.1, b"bytes");
        assert_eq!(call(&app, "GET", "/v1/blobs/..%2F..%2Fetc", Some(&token), vec![]).await.0, StatusCode::BAD_REQUEST);

        // A second account sees none of it.
        let code = s.invite("other").unwrap();
        let body = format!(r#"{{"account":"other","invite":"{code}","kdf":{KDF},"auth_key":"{key}"}}"#);
        let t3 = token_of(&call(&app, "POST", "/v1/register", None, body.into_bytes()).await.1);
        assert_eq!(call(&app, "GET", "/v1/header", Some(&t3), vec![]).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, "GET", &format!("/v1/blobs/{name}"), Some(&t3), vec![]).await.0, StatusCode::NOT_FOUND);
        let (_, b) = call(&app, "GET", "/v1/devices", Some(&t3), vec![]).await;
        assert_eq!(b, b"[]");

        // Password change, then sign out.
        let new_key = "ef".repeat(32);
        let body = format!(r#"{{"kdf":{KDF},"auth_key":"{new_key}"}}"#);
        assert_eq!(call(&app, "POST", "/v1/auth", Some(&token), body.into_bytes()).await.0, StatusCode::NO_CONTENT);
        let old = format!(r#"{{"account":"me","auth_key":"{key}"}}"#);
        assert_eq!(call(&app, "POST", "/v1/login", None, old.into_bytes()).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, "POST", "/v1/logout", Some(&token), vec![]).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, "GET", "/v1/devices", Some(&token), vec![]).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, "GET", "/v1/devices", Some(&token2), vec![]).await.0, StatusCode::OK, "other session unaffected");

        // Weak KDF settings refused.
        let weak = r#"{"m_kib":8,"t":1,"p":1,"salt":"00112233445566778899aabbccddeeff"}"#;
        let body = format!(r#"{{"kdf":{weak},"auth_key":"{new_key}"}}"#);
        assert_eq!(call(&app, "POST", "/v1/auth", Some(&token2), body.into_bytes()).await.0, StatusCode::BAD_REQUEST);
    }
}
