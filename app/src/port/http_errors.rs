//! Limits, error envelope, status
//! mapping and content types.

use super::json::{compact, to_lower_ascii};
use super::node::JsonNode;

/// `MaxRequestBodyBytes`: the 4 MiB POST body cap.
pub const MAX_REQUEST_BODY_BYTES: usize = 4 * 1024 * 1024;
/// `MaxQueryChars`: the 8 KiB query string cap.
pub const MAX_QUERY_CHARS: usize = 8 * 1024;
/// `MaxCollectRequests`: the nested request budget ceiling.
pub const MAX_COLLECT_REQUESTS: i64 = 10000;
/// `MaxCollectDepth`: the recursion depth ceiling.
pub const MAX_COLLECT_DEPTH: i64 = 5;
/// `MaxIdentifierChars`: the identifier/expression ceiling.
pub const MAX_IDENTIFIER_CHARS: usize = 4096;

/// The `Content-Type` every error envelope carries.
pub const JSON_CONTENT_TYPE: &str = "application/json; charset=utf-8";

/// A finished response: the status code, the `Content-Type` header and the
/// exact bytes of the body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// `req.respond(code, body, jsonHeaders)`.
    pub fn json(status: u16, body: Vec<u8>) -> Self {
        HttpResponse {
            status,
            content_type: JSON_CONTENT_TYPE.to_string(),
            body,
        }
    }

    /// `req.respond(code, body, headers)` with `contentTypeFor(format)`.
    pub fn rendered(format: &str, status: u16, body: Vec<u8>) -> Self {
        HttpResponse {
            status,
            content_type: format!("{}; charset=utf-8", content_type_for(format)),
            body,
        }
    }
}

/// `errorBody`: the compact `{"ok":false,"error":…}` envelope, extras in call
/// order after the first two keys.
pub fn error_body(error: &str, extras: Vec<(&str, JsonNode)>) -> Vec<u8> {
    let mut node = JsonNode::object(vec![
        ("ok", JsonNode::boolean(false)),
        ("error", JsonNode::string(error)),
    ]);
    for (key, value) in extras {
        node.set(key.as_bytes(), value);
    }
    compact(&node)
}

/// The `500 internal_error` the service answers with, `detail` only when the
/// handler caught something (`handleRequest`'s `/v1` wrapper).
pub fn internal_error(detail: Option<&str>) -> HttpResponse {
    let extras = match detail {
        Some(detail) => vec![("detail", JsonNode::string(detail))],
        None => Vec::new(),
    };
    HttpResponse::json(500, error_body("internal_error", extras))
}

/// `statusForErrorKind`: a service-level `error_kind` to an HTTP status.
pub fn status_for_error_kind(kind: &[u8]) -> u16 {
    match kind {
        b"input" | b"cli" => 400,
        b"resolution" => 404,
        b"access_denied" => 403,
        b"rate_limited" | b"budget" => 429,
        b"http" | b"transport" | b"request" => 502,
        b"parse" => 500,
        b"media" | b"policy" => 422,
        _ => 500,
    }
}

/// `contentTypeFor`: the media type without its charset parameter.
pub fn content_type_for(format: &str) -> &'static str {
    match to_lower_ascii(format).as_str() {
        "json" | "json-pretty" | "jsonl" => "application/json",
        _ => "text/plain",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_body_is_compact_and_ordered() {
        assert_eq!(
            error_body("missing_id", Vec::new()),
            b"{\"ok\":false,\"error\":\"missing_id\"}".as_slice()
        );
        assert_eq!(
            error_body(
                "request_too_large",
                vec![("limit_bytes", JsonNode::int(MAX_REQUEST_BODY_BYTES as i64))]
            ),
            b"{\"ok\":false,\"error\":\"request_too_large\",\"limit_bytes\":4194304}".as_slice()
        );
        assert_eq!(
            error_body(
                "invalid_field_type",
                vec![
                    ("field", JsonNode::string("profile")),
                    ("expected", JsonNode::string("string"))
                ]
            ),
            b"{\"ok\":false,\"error\":\"invalid_field_type\",\"field\":\"profile\",\"expected\":\"string\"}"
                .as_slice()
        );
    }

    #[test]
    fn status_mapping_matches_the_table() {
        assert_eq!(status_for_error_kind(b"input"), 400);
        assert_eq!(status_for_error_kind(b"cli"), 400);
        assert_eq!(status_for_error_kind(b"resolution"), 404);
        assert_eq!(status_for_error_kind(b"access_denied"), 403);
        assert_eq!(status_for_error_kind(b"rate_limited"), 429);
        assert_eq!(status_for_error_kind(b"budget"), 429);
        assert_eq!(status_for_error_kind(b"http"), 502);
        assert_eq!(status_for_error_kind(b"transport"), 502);
        assert_eq!(status_for_error_kind(b"request"), 502);
        assert_eq!(status_for_error_kind(b"parse"), 500);
        assert_eq!(status_for_error_kind(b"media"), 422);
        assert_eq!(status_for_error_kind(b"policy"), 422);
        assert_eq!(status_for_error_kind(b"other"), 500);
        assert_eq!(status_for_error_kind(b""), 500);
    }

    #[test]
    fn content_type_is_lowercased_without_stripping() {
        assert_eq!(content_type_for("json"), "application/json");
        assert_eq!(content_type_for("JSON"), "application/json");
        assert_eq!(content_type_for("json-pretty"), "application/json");
        assert_eq!(content_type_for("jsonl"), "application/json");
        assert_eq!(content_type_for("text"), "text/plain");
        assert_eq!(content_type_for("table"), "text/plain");
        assert_eq!(content_type_for(" json"), "text/plain");
        assert_eq!(content_type_for(""), "text/plain");
        assert_eq!(
            HttpResponse::rendered("jsonl", 200, Vec::new()).content_type,
            "application/json; charset=utf-8"
        );
    }

    #[test]
    fn internal_error_carries_the_detail_only_when_asked() {
        assert_eq!(
            internal_error(None).body,
            b"{\"ok\":false,\"error\":\"internal_error\"}".as_slice()
        );
        assert_eq!(
            internal_error(Some("boom")).body,
            b"{\"ok\":false,\"error\":\"internal_error\",\"detail\":\"boom\"}".as_slice()
        );
        assert_eq!(internal_error(None).status, 500);
    }
}
