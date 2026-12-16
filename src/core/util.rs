//! Small shared helpers used by more than one HTTP backend.
//!
//! Keeping these in one place means the `reqwest` and `impersonate` backends
//! percent-encode identically (see architecture review C2) — a `urlencode`
//! that diverged between the two would silently corrupt form/query bodies.

use reqwest::StatusCode;

use crate::core::error::{Error, Result};

/// Map a non-success HTTP status to the crate's protocol-level error.
///
/// The main HTTP client (`Client::fetch_with_retry`) and the impersonate
/// backend use the same classification: HTTP 4xx/5xx are
/// [`Error::UpstreamChanged`] with an `HTTP {code}` message, while transport
/// failures remain [`Error::Http`]. The Excel download helpers are a separate
/// raw-bytes path; checking the status before reading the body prevents an
/// HTML error page from being reported as a calamine parse failure.
pub(crate) fn ensure_http_success(origin: &'static str, status: StatusCode) -> Result<()> {
    if status.is_success() {
        return Ok(());
    }
    Err(Error::UpstreamChanged {
        origin,
        message: format!("HTTP {status}"),
    })
}

/// Percent-encode a string for a query string or `application/x-www-form-urlencoded`
/// body (RFC 3986). Unreserved alphanumerics and `- _ . ~` pass through; spaces
/// become `+`; everything else becomes `%XX`.
pub fn urlencode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => {
                out.push('%');
                out.push(hex_digit(b >> 4));
                out.push(hex_digit(b & 0x0f));
            }
        }
    }
    out
}

fn hex_digit(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        _ => (b'A' + (n - 10)) as char,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_status_is_ok() {
        assert!(ensure_http_success("sse", StatusCode::OK).is_ok());
        assert!(ensure_http_success("sse", StatusCode::NO_CONTENT).is_ok());
    }

    #[test]
    fn error_status_maps_to_upstream_changed() {
        for status in [
            StatusCode::NOT_FOUND,
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::SERVICE_UNAVAILABLE,
        ] {
            let err = ensure_http_success("cnindex", status).unwrap_err();
            match err {
                Error::UpstreamChanged { origin, message } => {
                    assert_eq!(origin, "cnindex");
                    assert!(
                        message.starts_with(&format!("HTTP {}", status.as_u16())),
                        "unexpected message: {message}"
                    );
                }
                other => panic!("expected UpstreamChanged, got {other:?}"),
            }
        }
    }

    #[test]
    fn encodes_spaces_and_specials() {
        assert_eq!(urlencode("a b"), "a+b");
        assert_eq!(urlencode("a&b=c"), "a%26b%3Dc");
        assert_eq!(urlencode("中文"), "%E4%B8%AD%E6%96%87");
    }
}
