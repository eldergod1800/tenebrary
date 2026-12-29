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
//! GET  /v1/log/{device}?after=N&limit=M {records: [{seq, data (base64)}], more?: true (cut short by size)}
//! PUT  /v1/log/{device}/{seq}           201, or 409 if the number is taken
//! POST /v1/log/{device}/remove          {seqs: [N, …]}, never the last one
//! GET  /v1/blobs                        ["<name>", …]
//! HEAD|GET|PUT /v1/blobs/{name}
//! POST /v1/blobs/remove                 {names: […]} → {removed: N}, not those used in the last day
//! PUT  /v1/reminders                    the sealed reminder plan (replaced)
//! POST /v1/reminders/token              → {token}, a plan token: good only for
//! GET  /v1/reminders                    … fetching the plan, and
//! DELETE /v1/reminders/token            … ending itself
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

use crate::db::{now_ms, valid_blob_name, valid_name, DbError, Login, Rekey, Store};

const MAX_BODY: usize = 64 << 20;
const MAX_RECORD: usize = 16 << 20;
/// Records in one answer, before base64 (clients take up to 80 MiB).
const MAX_PAGE: usize = 32 << 20;
/// From someone who isn't signed in.
const MAX_UNKNOWN: usize = 16 << 10;
const MAX_HEADER: usize = 1 << 20;
const MAX_PLAN: usize = 256 << 10;
/// An attachment used within this time isn't removed.
const BLOB_FRESH_MS: u64 = 86_400_000;

pub fn router(store: Store) -> Router {
    // Everything else asks for a token before it reads what is sent.
    let small = DefaultBodyLimit::max(MAX_UNKNOWN);
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/kdf", get(kdf))
        .route("/v1/register", post(register).layer(small))
        .route("/v1/login", post(login).layer(small))
        .route("/v1/logout", post(logout))
        .route("/v1/auth", post(set_auth))
        .route("/v1/header", get(get_header).put(put_header))
        .route("/v1/rekey/start", post(start_rekey))
        .route("/v1/rekey/log/{device}/{seq}", put(stage))
        .route("/v1/rekey/commit", post(commit_rekey))
        .route("/v1/devices", get(devices))
        .route("/v1/reminders", get(get_plan).put(put_plan))
        .route("/v1/reminders/token", post(new_plan_token).delete(drop_plan_token))
        .route("/v1/log/{device}", get(read_log))
        .route("/v1/log/{device}/{seq}", put(append))
        .route("/v1/log/{device}/remove", post(remove_records))
        .route("/v1/blobs", get(blobs))
        .route("/v1/blobs/remove", post(remove_blobs))
        .route("/v1/blobs/{name}", get(get_blob).head(head_blob).put(put_blob))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(axum::middleware::map_response(never_kept))
        .with_state(store)
}

/// No browser or proxy keeps a copy of an answer.
async fn never_kept(mut r: Response) -> Response {
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, header::HeaderValue::from_static("nosniff"));
    r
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

fn password_changed() -> ApiError {
    ApiError(StatusCode::PRECONDITION_FAILED, "the vault password was changed. Update Tenebrary on this device, then sign in with the new password".into())
}

type ApiResult<T> = Result<T, ApiError>;

/// The signed-in account, from the bearer token.
pub struct Account {
    id: i64,
    token: String,
}

fn bearer(parts: &Parts) -> ApiResult<String> {
    let v = parts.headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok());
    let t = v.and_then(|v| v.strip_prefix("Bearer ")).map(str::trim).filter(|t| t.len() == 64);
    t.map(str::to_string).ok_or_else(unauthorized)
}

/// Whose reminder plan a plan token may fetch. Such a token opens nothing
/// else, and a normal session token isn't one.
pub struct PlanReader {
    id: i64,
    token: String,
}

impl FromRequestParts<Store> for PlanReader {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, store: &Store) -> Result<Self, Self::Rejection> {
        let token = bearer(parts)?;
        let id = store.plan_token(&token)?.ok_or_else(unauthorized)?;
        Ok(PlanReader { id, token })
    }
}

impl FromRequestParts<Store> for Account {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, store: &Store) -> Result<Self, Self::Rejection> {
        let token = bearer(parts)?;
        let id = store.session(&token)?.ok_or_else(unauthorized)?;
        Ok(Account { id, token })
    }
}

/// A signed-in device that uses the vault's current master key. One that
/// doesn't know of a new password yet, or a version of the app that can't
/// (it doesn't send the header), reads and writes nothing.
pub struct Current(Account, u32);

impl FromRequestParts<Store> for Current {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, store: &Store) -> Result<Self, Self::Rejection> {
        let a = Account::from_request_parts(parts, store).await?;
        let theirs = parts.headers.get("vault-epoch").and_then(|v| v.to_str().ok()?.parse::<u32>().ok()).unwrap_or(0);
        if theirs != store.epoch(a.id)? {
            return Err(password_changed());
        }
        Ok(Current(a, theirs))
    }
}

fn decode_key(hex: &str) -> ApiResult<Vec<u8>> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("auth_key must be 32 bytes in hex"));
    }
    Ok((0..32).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()).collect())
}

/// Accepts only Argon2id settings that clients accept as well, and keeps
/// nothing else that was sent along: anyone may ask for them.
fn check_kdf(kdf: &serde_json::Value) -> ApiResult<String> {
    let n = |k: &str| kdf.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
    let salt = kdf.get("salt").and_then(|v| v.as_str()).unwrap_or("");
    let hex = (32..=128).contains(&salt.len()) && salt.len() % 2 == 0 && salt.bytes().all(|b| b.is_ascii_hexdigit());
    if !(64 * 1024..=256 * 1024).contains(&n("m_kib")) || !(3..=10).contains(&n("t")) || !(1..=4).contains(&n("p")) || !hex {
        return Err(bad("unacceptable kdf settings"));
    }
    Ok(json!({ "m_kib": n("m_kib"), "t": n("t"), "p": n("p"), "salt": salt }).to_string())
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
    let wrong = ApiError(StatusCode::UNAUTHORIZED, "wrong account or password".into());
    if !valid_name(&b.account) {
        return Err(wrong);
    }
    match s.login(&b.account, &key)? {
        Login::Token(token) => Ok(Json(json!({ "token": token }))),
        Login::Wrong => {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            Err(wrong)
        }
        Login::TooMany => Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "too many wrong passwords for this account. Wait a few minutes, then try again".into())),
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

async fn set_auth(State(s): State<Store>, Current(a, _): Current, Json(b): Json<AuthBody>) -> ApiResult<StatusCode> {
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
    if !s.set_header(a.id, &body)? {
        return Err(password_changed());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn start_rekey(State(s): State<Store>, Current(a, _): Current) -> ApiResult<StatusCode> {
    s.start_rekey(a.id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn stage(State(s): State<Store>, Current(a, _): Current, Path((device, seq)): Path<(Uuid, u64)>, body: Bytes) -> ApiResult<StatusCode> {
    check_record(seq, &body)?;
    Ok(if s.stage(a.id, device, seq, &body)? { StatusCode::CREATED } else { StatusCode::CONFLICT })
}

#[derive(Deserialize)]
struct RekeyBody {
    header: String,
    device: Uuid,
    records: u64,
    blobs: Vec<String>,
    seen: std::collections::BTreeMap<Uuid, u64>,
    kdf: serde_json::Value,
    auth_key: String,
}

async fn commit_rekey(State(s): State<Store>, Current(a, _): Current, Json(b): Json<RekeyBody>) -> ApiResult<StatusCode> {
    let header = base64::engine::general_purpose::STANDARD.decode(&b.header).map_err(|_| bad("not a vault header"))?;
    let id = vault_id_of(&header).ok_or_else(|| bad("not a vault header"))?;
    if header.len() > MAX_HEADER {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "header too large".into()));
    }
    if s.header(a.id)?.and_then(|h| vault_id_of(&h)).is_some_and(|old| old != id) {
        return Err(bad("this account holds a different vault"));
    }
    for name in &b.blobs {
        if !s.has_blob(a.id, blob_name(name)?)? {
            return Err(bad("an attachment is missing"));
        }
    }
    let r = Rekey { header, device: b.device, records: b.records, blobs: b.blobs, seen: b.seen, kdf: check_kdf(&b.kdf)?, auth_key: decode_key(&b.auth_key)? };
    Ok(if s.commit_rekey(a.id, &a.token, &r)? { StatusCode::NO_CONTENT } else { StatusCode::CONFLICT })
}

async fn put_plan(State(s): State<Store>, Current(a, _): Current, body: Bytes) -> ApiResult<StatusCode> {
    if body.is_empty() || body.len() > MAX_PLAN {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "reminder plan too large".into()));
    }
    s.set_plan(a.id, &body)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_plan(State(s): State<Store>, r: PlanReader) -> ApiResult<Response> {
    match s.plan(r.id)? {
        Some(p) => Ok(([(header::CONTENT_TYPE, "application/octet-stream")], p).into_response()),
        None => Ok(StatusCode::NOT_FOUND.into_response()),
    }
}

async fn new_plan_token(State(s): State<Store>, a: Account) -> ApiResult<Json<serde_json::Value>> {
    Ok(Json(json!({ "token": s.new_plan_token(a.id)? })))
}

async fn drop_plan_token(State(s): State<Store>, r: PlanReader) -> ApiResult<StatusCode> {
    s.drop_plan_token(&r.token)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn devices(State(s): State<Store>, Current(a, _): Current) -> ApiResult<Json<Vec<Uuid>>> {
    Ok(Json(s.devices(a.id)?))
}

#[derive(Deserialize)]
struct LogQuery {
    #[serde(default)]
    after: u64,
    limit: Option<usize>,
}

async fn read_log(State(s): State<Store>, Current(a, _): Current, Path(device): Path<Uuid>, Query(q): Query<LogQuery>) -> ApiResult<Json<serde_json::Value>> {
    let limit = q.limit.unwrap_or(500).clamp(1, 1000);
    let b64 = base64::engine::general_purpose::STANDARD;
    let (records, more) = s.read_log(a.id, device, q.after, limit, MAX_PAGE)?;
    let records: Vec<_> = records
        .into_iter()
        .map(|(seq, data)| json!({ "seq": seq, "data": b64.encode(data) }))
        .collect();
    let mut answer = json!({ "records": records });
    if more {
        answer["more"] = json!(true);
    }
    Ok(Json(answer))
}

fn check_record(seq: u64, body: &[u8]) -> ApiResult<()> {
    if seq == 0 || seq > i64::MAX as u64 {
        return Err(bad("bad record number"));
    }
    if body.is_empty() || body.len() > MAX_RECORD {
        return Err(ApiError(StatusCode::PAYLOAD_TOO_LARGE, "record too large".into()));
    }
    Ok(())
}

async fn append(State(s): State<Store>, Current(a, epoch): Current, Path((device, seq)): Path<(Uuid, u64)>, body: Bytes) -> ApiResult<StatusCode> {
    check_record(seq, &body)?;
    match s.append(a.id, device, seq, &body, epoch)? {
        Some(true) => Ok(StatusCode::CREATED),
        Some(false) => Ok(StatusCode::CONFLICT),
        None => Err(password_changed()),
    }
}

#[derive(Deserialize)]
struct RemoveBody {
    seqs: Vec<u64>,
}

async fn remove_records(State(s): State<Store>, Current(a, epoch): Current, Path(device): Path<Uuid>, Json(b): Json<RemoveBody>) -> ApiResult<StatusCode> {
    match s.remove_records(a.id, device, &b.seqs, epoch)? {
        Some(true) => Ok(StatusCode::NO_CONTENT),
        Some(false) => Err(bad("the last record can't be removed")),
        None => Err(password_changed()),
    }
}

fn blob_name(name: &str) -> ApiResult<&str> {
    if valid_blob_name(name) {
        Ok(name)
    } else {
        Err(bad("bad attachment name"))
    }
}

async fn head_blob(State(s): State<Store>, Current(a, _): Current, Path(name): Path<String>) -> ApiResult<StatusCode> {
    Ok(if s.has_blob(a.id, blob_name(&name)?)? { StatusCode::OK } else { StatusCode::NOT_FOUND })
}

async fn get_blob(State(s): State<Store>, Current(a, _): Current, Path(name): Path<String>) -> ApiResult<Response> {
    match s.get_blob(a.id, blob_name(&name)?)? {
        Some(b) => Ok(([(header::CONTENT_TYPE, "application/octet-stream")], b).into_response()),
        None => Ok(StatusCode::NOT_FOUND.into_response()),
    }
}

async fn put_blob(State(s): State<Store>, Current(a, _): Current, Path(name): Path<String>, body: Bytes) -> ApiResult<StatusCode> {
    if body.is_empty() {
        return Err(bad("empty attachment"));
    }
    s.put_blob(a.id, blob_name(&name)?, &body)?;
    Ok(StatusCode::CREATED)
}

async fn blobs(State(s): State<Store>, Current(a, _): Current) -> ApiResult<Json<Vec<String>>> {
    Ok(Json(s.blobs(a.id)?))
}

#[derive(Deserialize)]
struct RemoveBlobsBody {
    names: Vec<String>,
}

async fn remove_blobs(State(s): State<Store>, Current(a, epoch): Current, Json(b): Json<RemoveBlobsBody>) -> ApiResult<Json<serde_json::Value>> {
    for n in &b.names {
        blob_name(n)?;
    }
    match s.remove_blobs(a.id, &b.names, epoch, now_ms().saturating_sub(BLOB_FRESH_MS))? {
        Some(n) => Ok(Json(json!({ "removed": n }))),
        None => Err(password_changed()),
    }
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
    async fn sign_in_settings_look_the_same_for_unknown_accounts() {
        let s = store();
        let kdf = check_kdf(&serde_json::from_str(KDF).unwrap()).ok().unwrap();
        s.register("real", &s.invite("real").unwrap(), &kdf, &[1; 32]).unwrap().unwrap();
        let shape = |b: Vec<u8>| {
            let t = String::from_utf8(b).unwrap();
            let salt = serde_json::from_str::<serde_json::Value>(&t).unwrap()["salt"].as_str().unwrap().to_string();
            t.replace(&salt, &"x".repeat(salt.len()))
        };
        let app = router(s);
        let real = call(&app, "GET", "/v1/kdf?account=real", None, vec![]).await.1;
        let none = call(&app, "GET", "/v1/kdf?account=nobody", None, vec![]).await.1;
        assert_ne!(real, none);
        assert_eq!(shape(real), shape(none));
    }

    #[tokio::test]
    async fn answers_are_never_kept() {
        let app = router(store());
        for (method, uri) in [("GET", "/v1/kdf?account=me"), ("GET", "/v1/header"), ("POST", "/v1/login")] {
            let r = app.clone().oneshot(Request::builder().method(method).uri(uri).body(Body::empty()).unwrap()).await.unwrap();
            assert_eq!((r.headers()["cache-control"].as_bytes(), r.headers()["x-content-type-options"].as_bytes()), (&b"no-store"[..], &b"nosniff"[..]), "{uri}");
        }
    }

    #[test]
    fn only_the_known_kdf_settings_are_kept() {
        let mut v: serde_json::Value = serde_json::from_str(KDF).unwrap();
        let plain = check_kdf(&v).ok().unwrap();
        v["more"] = json!("x".repeat(1000));
        assert_eq!(check_kdf(&v).ok().unwrap(), plain);
        for (k, bad) in [("m_kib", json!(19 * 1024)), ("m_kib", json!(1 << 20)), ("t", json!(1)), ("t", json!(64)), ("p", json!(16)), ("salt", json!("zz".repeat(16))), ("salt", json!("00"))] {
            let mut v: serde_json::Value = serde_json::from_str(KDF).unwrap();
            v[k] = bad;
            assert!(check_kdf(&v).is_err(), "{v}");
        }
    }

    #[tokio::test]
    async fn big_logs_come_in_parts() {
        let s = store();
        let kdf = check_kdf(&serde_json::from_str(KDF).unwrap()).ok().unwrap();
        let token = s.register("me", &s.invite("me").unwrap(), &kdf, &[1; 32]).unwrap().unwrap();
        let app = router(s);
        let d = Uuid::now_v7();
        for seq in 1..=5 {
            assert_eq!(call(&app, "PUT", &format!("/v1/log/{d}/{seq}"), Some(&token), vec![7; 12 << 20]).await.0, StatusCode::CREATED);
        }
        let (mut after, mut pages) = (0, vec![]);
        loop {
            let v: serde_json::Value = serde_json::from_slice(&call(&app, "GET", &format!("/v1/log/{d}?after={after}"), Some(&token), vec![]).await.1).unwrap();
            let r = v["records"].as_array().unwrap();
            pages.push(r.len());
            after = r.last().unwrap()["seq"].as_u64().unwrap();
            if v["more"] != true {
                break;
            }
        }
        assert_eq!((pages, after), (vec![2, 2, 1], 5));
    }

    #[tokio::test]
    async fn guessing_passwords_is_limited() {
        let s = store();
        let kdf = check_kdf(&serde_json::from_str(KDF).unwrap()).ok().unwrap();
        for name in ["me", "other"] {
            s.register(name, &s.invite(name).unwrap(), &kdf, &[1; 32]).unwrap().unwrap();
        }
        let app = router(s.clone());
        let body = |name: &str, key: &str| format!(r#"{{"account":"{name}","auth_key":"{}"}}"#, key.repeat(32)).into_bytes();
        let token = token_of(&call(&app, "POST", "/v1/login", None, body("me", "01")).await.1);
        for name in ["me", "nobody"] {
            // all at the same time
            let tries: Vec<_> = (0..60).map(|_| { let (app, b) = (app.clone(), body(name, "02")); tokio::spawn(async move { call(&app, "POST", "/v1/login", None, b).await.0 }) }).collect();
            let mut looked_at = 0;
            for t in tries {
                match t.await.unwrap() {
                    StatusCode::UNAUTHORIZED => looked_at += 1,
                    st => assert_eq!(st, StatusCode::TOO_MANY_REQUESTS),
                }
            }
            assert_eq!(looked_at, 20, "{name}");
        }
        // Not even the right one now; who is signed in goes on, and so do others.
        assert_eq!(call(&app, "POST", "/v1/login", None, body("me", "01")).await.0, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(call(&app, "GET", "/v1/devices", Some(&token), vec![]).await.0, StatusCode::OK);
        for _ in 0..50 {
            assert_eq!(call(&app, "POST", "/v1/login", None, body("other", "01")).await.0, StatusCode::OK, "right passwords don't count");
        }
    }

    #[tokio::test]
    async fn strangers_can_only_send_little() {
        let app = router(store());
        for uri in ["/v1/login", "/v1/register"] {
            let big = format!(r#"{{"account":"{}"}}"#, "a".repeat(20 << 10)).into_bytes();
            assert_eq!(call(&app, "POST", uri, None, big).await.0, StatusCode::PAYLOAD_TOO_LARGE, "{uri}");
        }
        // refused before the content is read
        assert_eq!(call(&app, "PUT", "/v1/header", None, vec![0; 1 << 20]).await.0, StatusCode::UNAUTHORIZED);
    }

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

        // Reminder plan: a session writes it, only a plan token reads it,
        // and a plan token opens nothing else.
        let (st, b) = call(&app, "POST", "/v1/reminders/token", Some(&token), vec![]).await;
        assert_eq!(st, StatusCode::OK);
        let plan = token_of(&b);
        assert_eq!(call(&app, "GET", "/v1/reminders", Some(&plan), vec![]).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, "PUT", "/v1/reminders", Some(&token), b"p1".to_vec()).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, "PUT", "/v1/reminders", Some(&token), b"p2".to_vec()).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, "PUT", "/v1/reminders", Some(&token), vec![1; MAX_PLAN + 1]).await.0, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(call(&app, "GET", "/v1/reminders", Some(&plan), vec![]).await.1, b"p2");
        assert_eq!(call(&app, "GET", "/v1/reminders", None, vec![]).await.0, StatusCode::UNAUTHORIZED);
        for (m, uri) in [
            ("PUT", "/v1/reminders".to_string()),
            ("POST", "/v1/reminders/token".into()),
            ("GET", "/v1/header".into()),
            ("PUT", "/v1/header".into()),
            ("GET", "/v1/devices".into()),
            ("GET", format!("/v1/log/{dev}")),
            ("PUT", format!("/v1/log/{dev}/3")),
            ("GET", format!("/v1/blobs/{name}")),
            ("PUT", format!("/v1/blobs/{name}")),
            ("POST", "/v1/logout".into()),
        ] {
            assert_eq!(call(&app, m, &uri, Some(&plan), b"x".to_vec()).await.0, StatusCode::UNAUTHORIZED, "{m} {uri}");
        }
        let (_, b) = call(&app, "POST", "/v1/reminders/token", Some(&t3), vec![]).await;
        assert_eq!(call(&app, "GET", "/v1/reminders", Some(&token_of(&b)), vec![]).await.0, StatusCode::NOT_FOUND, "other account");
        assert_eq!(call(&app, "DELETE", "/v1/reminders/token", Some(&plan), vec![]).await.0, StatusCode::NO_CONTENT);
        assert_eq!(call(&app, "GET", "/v1/reminders", Some(&plan), vec![]).await.0, StatusCode::UNAUTHORIZED);
        // sign-out on the server ends these too
        let code2 = s.invite("third").unwrap();
        let body = format!(r#"{{"account":"third","invite":"{code2}","kdf":{KDF},"auth_key":"{key}"}}"#);
        let t4 = token_of(&call(&app, "POST", "/v1/register", None, body.into_bytes()).await.1);
        let p4 = token_of(&call(&app, "POST", "/v1/reminders/token", Some(&t4), vec![]).await.1);
        s.revoke_sessions("third").unwrap();
        assert_eq!(call(&app, "GET", "/v1/reminders", Some(&p4), vec![]).await.0, StatusCode::UNAUTHORIZED);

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
