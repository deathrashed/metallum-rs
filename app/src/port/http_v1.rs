//! `/v1` data API: path extraction, the
//! per-resource services and the result rendering.

use std::collections::HashMap;

use super::args::get_opt;
use super::capabilities_discography::discography_json;
use super::capabilities_lyrics::lyrics_json;
use super::capabilities_section::band_section_json;
use super::collect_entity::collect_entity;
use super::collect_network::{CollectRequest, selected_sections};
use super::commands_search::parse_int_option;
use super::config::load_config;
use super::entity_service::entity_from_identifier;
use super::fetch::Fetcher;
use super::http_errors::{
    HttpResponse, MAX_COLLECT_DEPTH, MAX_COLLECT_REQUESTS, MAX_IDENTIFIER_CHARS,
    MAX_REQUEST_BODY_BYTES, error_body, internal_error, status_for_error_kind,
};
use super::http_render::{
    Params, RenderParams, decode_url, merge_options, param, param_or, parse_render_params,
    query_params, render_over_http,
};
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::query::run_query_on;

/// The `sections` a collect payload may switch on, in the order they are checked.
const SECTIONS: [&str; 6] = ["members", "albums", "reviews", "similar", "links", "lyrics"];

/// `extractV1`: `("/band", "/x/y")` → `("band", "x/y")` with the id
/// percent-decoded. A path without two segments extracts `("", "")`.
pub fn extract_v1(path: &[u8]) -> (String, Vec<u8>) {
    let mut start = 0;
    let mut end = path.len();
    while start < end && path[start] == b'/' {
        start += 1;
    }
    while end > start && path[end - 1] == b'/' {
        end -= 1;
    }
    let parts: Vec<&[u8]> = path[start..end].split(|byte| *byte == b'/').collect();
    if parts.len() >= 2 && parts[0] == b"v1".as_slice() {
        let resource = String::from_utf8_lossy(parts[1]).into_owned();
        if parts.len() >= 3 {
            let mut joined: Vec<u8> = Vec::new();
            for (index, part) in parts[2..].iter().enumerate() {
                if index > 0 {
                    joined.push(b'/');
                }
                joined.extend_from_slice(part);
            }
            return (resource, decode_url(&joined, true));
        }
        return (resource, Vec::new());
    }
    (String::new(), Vec::new())
}

fn limit_bytes_response(error: &str) -> HttpResponse {
    HttpResponse::json(
        413,
        error_body(
            error,
            vec![("limit_bytes", JsonNode::int(MAX_REQUEST_BODY_BYTES as i64))],
        ),
    )
}

fn method_not_allowed(allowed: &str) -> HttpResponse {
    HttpResponse::json(
        405,
        error_body(
            "method_not_allowed",
            vec![("allowed", JsonNode::string(allowed))],
        ),
    )
}

fn invalid_field_type(field: &str, expected: &str) -> HttpResponse {
    HttpResponse::json(
        400,
        error_body(
            "invalid_field_type",
            vec![
                ("field", JsonNode::string(field)),
                ("expected", JsonNode::string(expected)),
            ],
        ),
    )
}

fn limit_response(error: &str, limit: i64) -> HttpResponse {
    HttpResponse::json(
        400,
        error_body(error, vec![("limit", JsonNode::int(limit))]),
    )
}

fn limit_chars_response(error: &str, limit: usize) -> HttpResponse {
    HttpResponse::json(
        400,
        error_body(error, vec![("limit_chars", JsonNode::int(limit as i64))]),
    )
}

fn require_get(method: &str, resource: &str, id: &[u8]) -> Option<HttpResponse> {
    if method != "GET" {
        return Some(method_not_allowed("GET"));
    }
    if id.is_empty() {
        return Some(HttpResponse::json(
            400,
            error_body("missing_id", vec![("resource", JsonNode::string(resource))]),
        ));
    }
    None
}

fn make_fetcher(base: &HashMap<String, String>, params: &Params) -> Result<Fetcher, String> {
    let options = merge_options(base, params);
    let config = load_config(&get_opt(&options, "config", ""))?;
    Ok(Fetcher::new(config))
}

fn flag(value: bool) -> String {
    if value {
        "true".to_string()
    } else {
        String::new()
    }
}

/// `respondResult`: render through the shared renderer, then map the status.
fn respond_result(value: &JsonNode, params: &Params) -> Result<HttpResponse, String> {
    let render_params: RenderParams = parse_render_params(params);
    let body = render_over_http(value, &render_params)?;
    let status = if matches!(value.get("ok"), Some(JsonNode::Bool(true))) {
        200
    } else if let Some(kind) = value.get("error_kind") {
        status_for_error_kind(kind.as_str().unwrap_or(&[]))
    } else {
        502
    };
    Ok(HttpResponse::rendered(&render_params.format, status, body))
}

fn handle_query(method: &str, body: &[u8], params: &Params) -> Result<HttpResponse, String> {
    if method != "POST" {
        return Ok(method_not_allowed("POST"));
    }
    let payload = match parse_json(body) {
        Ok(payload) => payload,
        Err(_) => {
            return Ok(HttpResponse::json(
                400,
                error_body("invalid_json", Vec::new()),
            ));
        }
    };
    let expression = payload
        .get("expr")
        .and_then(JsonNode::as_str)
        .map(<[u8]>::to_vec)
        .unwrap_or_default();
    if expression.is_empty() {
        return Ok(HttpResponse::json(
            400,
            error_body("missing_expr", Vec::new()),
        ));
    }
    if expression.len() > MAX_IDENTIFIER_CHARS {
        return Ok(limit_chars_response("expr_too_long", MAX_IDENTIFIER_CHARS));
    }
    let data = match payload.get("data") {
        Some(data) if data.is_array() || data.is_object() => data,
        _ => {
            return Ok(HttpResponse::json(
                400,
                error_body("missing_data", Vec::new()),
            ));
        }
    };
    let value = run_query_on(data, &String::from_utf8_lossy(&expression))?;
    respond_result(&value, params)
}

fn handle_collect(
    method: &str,
    body: &[u8],
    params: &Params,
    base: &HashMap<String, String>,
) -> Result<HttpResponse, String> {
    if method != "POST" {
        return Ok(method_not_allowed("POST"));
    }
    let payload = match parse_json(body) {
        Ok(payload) => payload,
        Err(_) => {
            return Ok(HttpResponse::json(
                400,
                error_body("invalid_json", Vec::new()),
            ));
        }
    };
    let kind = payload
        .get("kind")
        .and_then(JsonNode::as_str)
        .map(<[u8]>::to_vec)
        .unwrap_or_default();
    let identifier = payload
        .get("identifier")
        .and_then(JsonNode::as_str)
        .map(<[u8]>::to_vec)
        .unwrap_or_default();
    if kind.is_empty() || identifier.is_empty() {
        return Ok(HttpResponse::json(
            400,
            error_body("missing_identifier", Vec::new()),
        ));
    }
    if identifier.len() > MAX_IDENTIFIER_CHARS {
        return Ok(limit_chars_response(
            "identifier_too_long",
            MAX_IDENTIFIER_CHARS,
        ));
    }
    let mut options = merge_options(base, params);
    if let Some(node) = payload.get("profile") {
        match node.as_str() {
            Some(text) => {
                options.insert(
                    "profile".to_string(),
                    String::from_utf8_lossy(text).into_owned(),
                );
            }
            None => return Ok(invalid_field_type("profile", "string")),
        }
    }
    if let Some(node) = payload.get("plan") {
        match node {
            JsonNode::Bool(value) => {
                options.insert("plan".to_string(), flag(*value));
            }
            _ => return Ok(invalid_field_type("plan", "bool")),
        }
    }
    if let Some(node) = payload.get("max_requests") {
        let JsonNode::Int(value) = node else {
            return Ok(invalid_field_type("max_requests", "int"));
        };
        if *value < 0 {
            return Ok(limit_response(
                "max_requests_negative",
                MAX_COLLECT_REQUESTS,
            ));
        }
        if *value > MAX_COLLECT_REQUESTS {
            return Ok(limit_response(
                "max_requests_too_large",
                MAX_COLLECT_REQUESTS,
            ));
        }
        options.insert("max-requests".to_string(), value.to_string());
    }
    if let Some(node) = payload.get("max_depth") {
        let JsonNode::Int(value) = node else {
            return Ok(invalid_field_type("max_depth", "int"));
        };
        if *value < 0 {
            return Ok(limit_response("max_depth_negative", MAX_COLLECT_DEPTH));
        }
        if *value > MAX_COLLECT_DEPTH {
            return Ok(limit_response("max_depth_too_large", MAX_COLLECT_DEPTH));
        }
        options.insert("max-depth".to_string(), value.to_string());
    }
    for section in SECTIONS {
        if let Some(node) = payload.get(section) {
            match node {
                JsonNode::Bool(value) => {
                    options.insert(section.to_string(), flag(*value));
                }
                _ => return Ok(invalid_field_type(section, "bool")),
            }
        }
    }
    let mut config = load_config(&get_opt(&options, "config", ""))?;
    config.apply_runtime_overrides(&options)?;
    let mut fetcher = Fetcher::new(config);
    match options.get("max-requests") {
        Some(raw) => {
            let limit = parse_int_option(raw).unwrap_or(MAX_COLLECT_REQUESTS);
            fetcher.set_request_limit(limit);
        }
        None => {
            let limit = fetcher.config.limits.max_requests.min(MAX_COLLECT_REQUESTS);
            fetcher.set_request_limit(limit);
        }
    }
    let max_depth = parse_int_option(&get_opt(&options, "max-depth", "1")).unwrap_or(1);
    let request = CollectRequest {
        kind: String::from_utf8_lossy(&kind).into_owned(),
        identifier: String::from_utf8_lossy(&identifier).into_owned(),
        sections: selected_sections(&options),
        max_depth,
        profile: get_opt(&options, "profile", ""),
        dry_run: options.contains_key("dry-run"),
        refresh: options.contains_key("refresh"),
        no_cache: options.contains_key("no-cache"),
        plan_only: options.contains_key("plan"),
    };
    let value = collect_entity(&mut fetcher, &request)?;
    respond_result(&value, params)
}

fn route(
    method: &str,
    path: &[u8],
    body: &[u8],
    query: &[u8],
    base: &HashMap<String, String>,
) -> Result<HttpResponse, String> {
    if matches!(method, "POST" | "PUT" | "PATCH") && body.len() > MAX_REQUEST_BODY_BYTES {
        return Ok(limit_bytes_response("request_too_large"));
    }
    let params = query_params(query);
    let (resource, id) = extract_v1(path);
    match resource.as_str() {
        "band" | "album" => {
            if let Some(response) = require_get(method, &resource, &id) {
                return Ok(response);
            }
            let mut fetcher = make_fetcher(base, &params)?;
            let options = merge_options(base, &params);
            let identifier = String::from_utf8_lossy(&id).into_owned();
            let value = entity_from_identifier(&mut fetcher, &resource, &identifier, &options)?;
            respond_result(&value, &params)
        }
        "discography" => {
            if let Some(response) = require_get(method, "discography", &id) {
                return Ok(response);
            }
            let mut fetcher = make_fetcher(base, &params)?;
            let options = merge_options(base, &params);
            let value = discography_json(
                &mut fetcher,
                &id,
                param_or(&params, "category", b"all"),
                b"",
                param(&params, "country"),
                param(&params, "genre"),
                options.contains_key("dry-run"),
                options.contains_key("refresh"),
                options.contains_key("no-cache"),
            )?;
            respond_result(&value, &params)
        }
        "similar" | "reviews" | "links" => {
            if let Some(response) = require_get(method, &resource, &id) {
                return Ok(response);
            }
            let mut fetcher = make_fetcher(base, &params)?;
            let options = merge_options(base, &params);
            let value = band_section_json(
                &mut fetcher,
                resource.as_bytes(),
                &id,
                b"",
                options.contains_key("dry-run"),
                options.contains_key("refresh"),
                options.contains_key("no-cache"),
            )?;
            respond_result(&value, &params)
        }
        "lyrics" => {
            if let Some(response) = require_get(method, "lyrics", &id) {
                return Ok(response);
            }
            let mut fetcher = make_fetcher(base, &params)?;
            let options = merge_options(base, &params);
            let value = lyrics_json(
                &mut fetcher,
                &id,
                param(&params, "artist"),
                options.contains_key("dry-run"),
                options.contains_key("refresh"),
                options.contains_key("no-cache"),
            )?;
            respond_result(&value, &params)
        }
        "query" => handle_query(method, body, &params),
        "collect" => handle_collect(method, body, &params, base),
        _ => Ok(HttpResponse::json(
            404,
            error_body(
                "unknown_resource",
                vec![("resource", JsonNode::string(&resource))],
            ),
        )),
    }
}

/// `handleV1` plus `handleRequest`'s `try/except`: an exception inside the
/// handler becomes `500 internal_error` with the message as `detail`.
pub fn handle_v1(
    method: &str,
    path: &[u8],
    body: &[u8],
    query: &[u8],
    base: &HashMap<String, String>,
) -> HttpResponse {
    match route(method, path, body, query, base) {
        Ok(response) => response,
        Err(message) => internal_error(Some(&message)),
    }
}

#[cfg(test)]
#[path = "http_v1_tests.rs"]
mod tests;
