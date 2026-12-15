//! Tests for `http_v1.rs`: path extraction, the guard order and the error envelopes.

use std::collections::HashMap;

use super::*;

fn body_of(response: &HttpResponse) -> String {
    String::from_utf8_lossy(&response.body).into_owned()
}

fn empty_base() -> HashMap<String, String> {
    HashMap::new()
}

#[test]
fn extract_v1_is_exact() {
    assert_eq!(extract_v1(b"/v1/band").0, "band");
    assert_eq!(extract_v1(b"/v1/band").1, b"");
    let (resource, id) =
        extract_v1(b"/v1/band/https%3A%2F%2Fwww.metal-archives.com%2Fbands%2FDeath%2F141");
    assert_eq!(resource, "band");
    assert_eq!(id, b"https://www.metal-archives.com/bands/Death/141");
    // `+` decodes to a space, like `decodeUrl`'s default.
    assert_eq!(extract_v1(b"/v1/band/a+b").1, b"a b");
    assert_eq!(extract_v1(b"/v1/band/a/b/c").1, b"a/b/c");
    assert_eq!(extract_v1(b"/v1/"), ("".to_string(), Vec::new()));
    // `strip(chars = {'/'})` leaves `v1//band` → (`""`, `band`).
    assert_eq!(extract_v1(b"/v1//band"), ("".to_string(), b"band".to_vec()));
    assert_eq!(extract_v1(b"/other"), ("".to_string(), Vec::new()));
}

#[test]
fn missing_id_and_method_errors() {
    let missing = handle_v1("GET", b"/v1/band", b"", b"", &empty_base());
    assert_eq!(missing.status, 400);
    assert_eq!(
        body_of(&missing),
        "{\"ok\":false,\"error\":\"missing_id\",\"resource\":\"band\"}"
    );

    let post = handle_v1("POST", b"/v1/album/x", b"{}", b"", &empty_base());
    assert_eq!(post.status, 405);
    assert_eq!(
        body_of(&post),
        "{\"ok\":false,\"error\":\"method_not_allowed\",\"allowed\":\"GET\"}"
    );

    let unknown = handle_v1("GET", b"/v1/nope/x", b"", b"", &empty_base());
    assert_eq!(unknown.status, 404);
    assert_eq!(
        body_of(&unknown),
        "{\"ok\":false,\"error\":\"unknown_resource\",\"resource\":\"nope\"}"
    );
}

#[test]
fn query_payload_validation() {
    let no_method = handle_v1("GET", b"/v1/query", b"", b"", &empty_base());
    assert_eq!(no_method.status, 405);
    assert_eq!(
        body_of(&no_method),
        "{\"ok\":false,\"error\":\"method_not_allowed\",\"allowed\":\"POST\"}"
    );

    let invalid = handle_v1("POST", b"/v1/query", b"nope", b"", &empty_base());
    assert_eq!(
        body_of(&invalid),
        "{\"ok\":false,\"error\":\"invalid_json\"}"
    );

    let missing_expr = handle_v1("POST", b"/v1/query", b"{\"data\": {}}", b"", &empty_base());
    assert_eq!(
        body_of(&missing_expr),
        "{\"ok\":false,\"error\":\"missing_expr\"}"
    );

    let missing_data = handle_v1(
        "POST",
        b"/v1/query",
        b"{\"expr\": \"count\"}",
        b"",
        &empty_base(),
    );
    assert_eq!(
        body_of(&missing_data),
        "{\"ok\":false,\"error\":\"missing_data\"}"
    );

    let scalar_data = handle_v1(
        "POST",
        b"/v1/query",
        b"{\"expr\": \"count\", \"data\": 5}",
        b"",
        &empty_base(),
    );
    assert_eq!(
        body_of(&scalar_data),
        "{\"ok\":false,\"error\":\"missing_data\"}"
    );
}

#[test]
fn collect_payload_validation_order() {
    let missing = handle_v1(
        "POST",
        b"/v1/collect",
        b"{\"kind\": \"band\"}",
        b"",
        &empty_base(),
    );
    assert_eq!(missing.status, 400);
    assert_eq!(
        body_of(&missing),
        "{\"ok\":false,\"error\":\"missing_identifier\"}"
    );

    let profile = handle_v1(
        "POST",
        b"/v1/collect",
        b"{\"kind\": \"band\", \"identifier\": \"x\", \"profile\": 1}",
        b"",
        &empty_base(),
    );
    assert_eq!(
        body_of(&profile),
        "{\"ok\":false,\"error\":\"invalid_field_type\",\"field\":\"profile\",\"expected\":\"string\"}"
    );

    let negative = handle_v1(
        "POST",
        b"/v1/collect",
        b"{\"kind\": \"band\", \"identifier\": \"x\", \"max_requests\": -1}",
        b"",
        &empty_base(),
    );
    assert_eq!(
        body_of(&negative),
        "{\"ok\":false,\"error\":\"max_requests_negative\",\"limit\":10000}"
    );

    let too_large = handle_v1(
        "POST",
        b"/v1/collect",
        b"{\"kind\": \"band\", \"identifier\": \"x\", \"max_requests\": 10001}",
        b"",
        &empty_base(),
    );
    assert_eq!(
        body_of(&too_large),
        "{\"ok\":false,\"error\":\"max_requests_too_large\",\"limit\":10000}"
    );

    let depth = handle_v1(
        "POST",
        b"/v1/collect",
        b"{\"kind\": \"band\", \"identifier\": \"x\", \"max_depth\": 6}",
        b"",
        &empty_base(),
    );
    assert_eq!(
        body_of(&depth),
        "{\"ok\":false,\"error\":\"max_depth_too_large\",\"limit\":5}"
    );

    let section = handle_v1(
        "POST",
        b"/v1/collect",
        b"{\"kind\": \"band\", \"identifier\": \"x\", \"albums\": 1}",
        b"",
        &empty_base(),
    );
    assert_eq!(
        body_of(&section),
        "{\"ok\":false,\"error\":\"invalid_field_type\",\"field\":\"albums\",\"expected\":\"bool\"}"
    );

    let long_identifier = format!(
        "{{\"kind\": \"band\", \"identifier\": \"{}\"}}",
        "x".repeat(MAX_IDENTIFIER_CHARS + 1)
    );
    let too_long = handle_v1(
        "POST",
        b"/v1/collect",
        long_identifier.as_bytes(),
        b"",
        &empty_base(),
    );
    assert_eq!(
        body_of(&too_long),
        "{\"ok\":false,\"error\":\"identifier_too_long\",\"limit_chars\":4096}"
    );
}
