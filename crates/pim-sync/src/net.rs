//! Sends one HTTP request and waits for the answer: over ureq, or in a
//! browser over the browser's own networking.

use crate::{Error, Result};

const MAX_DOWNLOAD: u64 = 80 << 20;

pub(crate) struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

#[cfg(not(target_family = "wasm"))]
pub(crate) struct Sender(ureq::Agent);

#[cfg(not(target_family = "wasm"))]
impl Sender {
    pub fn new() -> Sender {
        use std::time::Duration;
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            // A redirect could lead off to plain http.
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(120)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .build();
        Sender(config.into())
    }

    pub fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> Result<Answer> {
        let mut req = ureq::http::Request::builder().method(method).uri(url);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let bad = |e: ureq::http::Error| Error::Target(format!("bad request: {e}"));
        let mut res = match body {
            Some(b) => self.0.run(req.body(b).map_err(bad)?),
            // Says "no content" even where some is usual (POST).
            None if method == "POST" => self.0.run(req.body(&[][..]).map_err(bad)?),
            None => self.0.run(req.body(()).map_err(bad)?),
        }
        .map_err(net)?;
        let status = res.status().as_u16();
        let body = if method == "HEAD" { Vec::new() } else { res.body_mut().with_config().limit(MAX_DOWNLOAD).read_to_vec().map_err(net)? };
        Ok(Answer { status, body })
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn net(e: ureq::Error) -> Error {
    Error::Unreachable(e.to_string())
}

#[cfg(target_family = "wasm")]
pub(crate) struct Sender;

/// Needs a web worker: only there may a page wait for an answer.
#[cfg(target_family = "wasm")]
impl Sender {
    pub fn new() -> Sender {
        Sender
    }

    pub fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> Result<Answer> {
        // The browser says no more than this.
        let failed = |_| Error::Unreachable("no answer".into());
        let x = web_sys::XmlHttpRequest::new().map_err(failed)?;
        x.open_with_async(method, url, false).map_err(failed)?;
        x.set_response_type(web_sys::XmlHttpRequestResponseType::Arraybuffer);
        x.set_timeout(120_000);
        for (k, v) in headers {
            x.set_request_header(k, v).map_err(failed)?;
        }
        x.send_with_opt_u8_array(body).map_err(failed)?;
        let status = x.status().map_err(failed)?;
        if status == 0 {
            return Err(Error::Unreachable("no answer".into()));
        }
        let body = x.response().ok().filter(|b| b.is_object()).map(|b| js_sys::Uint8Array::new(&b).to_vec()).unwrap_or_default();
        if body.len() as u64 > MAX_DOWNLOAD {
            return Err(Error::Target("the answer is too big".into()));
        }
        Ok(Answer { status, body })
    }
}
