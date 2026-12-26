//! What the About page shows, the same on every front end.

use serde_json::json;

/// Where people can donate. Empty: the About pages show nothing about it.
pub const DONATE_URL: &str = "";

/// JSON {version, summary, audit, license, donate, qr}. `qr` is the donate
/// link as a QR code: one string per row, '1' for a dark square; [] without.
pub fn about() -> String {
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "summary": "A private, local-first app for your notes, memos, to-dos, habits, journal and important dates. Everything is encrypted on your own device.",
        "audit": "Tenebrary has not had an independent security audit.",
        "license": "Free software under the GNU General Public License, version 3 or later. It comes with no warranty.",
        "donate": DONATE_URL,
        "qr": qr(DONATE_URL),
    })
    .to_string()
}

fn qr(text: &str) -> Vec<String> {
    use qrcodegen::{QrCode, QrCodeEcc};
    if text.is_empty() {
        return Vec::new();
    }
    let Ok(code) = QrCode::encode_text(text, QrCodeEcc::Medium) else { return Vec::new() };
    (0..code.size()).map(|y| (0..code.size()).map(|x| if code.get_module(x, y) { '1' } else { '0' }).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn donate_link_is_real_or_absent() {
        assert!(DONATE_URL.is_empty() || DONATE_URL.starts_with("https://"));
        assert!(qr("").is_empty());
        let q = qr("https://example.com/donate");
        assert!(q.len() >= 21 && q.iter().all(|r| r.len() == q.len()), "square");
        assert!(q[0].starts_with("1111111"), "finder pattern in the corner");
    }
}
