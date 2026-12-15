//! Query decoding, render parameter
//! parsing and the `/render` handler.

use std::collections::HashMap;

use super::http_errors::{HttpResponse, MAX_REQUEST_BODY_BYTES, error_body, internal_error};
use super::json::{is_strip_space, strip_space};
use super::json_parse::parse_json;
use super::node::JsonNode;
use super::render::render_value;

/// A decoded query string: last occurrence of a key wins, like the `Table`
/// `queryParams` builds.
pub type Params = HashMap<Vec<u8>, Vec<u8>>;

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// `decodePercent`: `%xx` when both digits are hex, the `%` alone otherwise.
fn decode_percent(value: &[u8], index: usize) -> (u8, usize) {
    if index + 2 < value.len()
        && let (Some(high), Some(low)) = (hex_digit(value[index + 1]), hex_digit(value[index + 2]))
    {
        return ((high << 4) | low, index + 2);
    }
    (b'%', index)
}

/// `decodeUrl`: percent escapes plus (by default) `+` as a space.
pub fn decode_url(value: &[u8], decode_plus: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    let mut index = 0;
    while index < value.len() {
        match value[index] {
            b'%' => {
                let (byte, next) = decode_percent(value, index);
                out.push(byte);
                index = next;
            }
            b'+' if decode_plus => out.push(b' '),
            byte => out.push(byte),
        }
        index += 1;
    }
    out
}

/// `decodeQuery`: pairs separated by `&`, split at the first `=`, both halves
/// decoded.
pub fn query_params(query: &[u8]) -> Params {
    let mut params = Params::new();
    if query.is_empty() {
        // `decodeQuery("")` yields no pairs at all, not one empty one.
        return params;
    }
    for pair in query.split(|byte| *byte == b'&') {
        let (name, value) = match pair.iter().position(|byte| *byte == b'=') {
            Some(index) => (&pair[..index], &pair[index + 1..]),
            None => (pair, &b""[..]),
        };
        params.insert(decode_url(name, true), decode_url(value, true));
    }
    params
}

/// `params.getOrDefault(name, "")`.
pub fn param<'a>(params: &'a Params, name: &str) -> &'a [u8] {
    match params.get(name.as_bytes()) {
        Some(value) => value,
        None => &[],
    }
}

/// `params.getOrDefault(name, default)`.
pub fn param_or<'a>(params: &'a Params, name: &str, default: &'a [u8]) -> &'a [u8] {
    match params.get(name.as_bytes()) {
        Some(value) => value,
        None => default,
    }
}

/// `mergeOptions`: the base options with the per-request query parameters
/// overlaid.
pub fn merge_options(base: &HashMap<String, String>, params: &Params) -> HashMap<String, String> {
    let mut merged = base.clone();
    for (key, value) in params {
        merged.insert(
            String::from_utf8_lossy(key).into_owned(),
            String::from_utf8_lossy(value).into_owned(),
        );
    }
    merged
}

/// `parseRenderParams`: the universal render controls.
pub struct RenderParams {
    pub format: String,
    pub select: Vec<u8>,
    pub view: String,
    pub value_only: bool,
}

pub fn parse_render_params(params: &Params) -> RenderParams {
    let format = match params.get(b"format".as_slice()) {
        Some(value) => String::from_utf8_lossy(value).into_owned(),
        None => "json".to_string(),
    };
    let select = param(params, "select").to_vec();
    let view = match params.get(b"view".as_slice()) {
        Some(value) => String::from_utf8_lossy(value).into_owned(),
        None => "canonical".to_string(),
    };
    let raw_value = param(params, "value");
    let value_only = !raw_value.is_empty() && raw_value != b"0" && raw_value != b"false";
    RenderParams {
        format,
        select,
        view,
        value_only,
    }
}

/// The `select` parameter split on `,`, each trimmed, empties dropped.
pub fn split_selections(select: &[u8]) -> Vec<String> {
    select
        .split(|byte| *byte == b',')
        .map(|item| String::from_utf8_lossy(item).into_owned())
        .map(|item| strip_space(&item).to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

/// `renderOverHttp`: the select split plus `render.renderValue`.
pub fn render_over_http(input: &JsonNode, params: &RenderParams) -> Result<Vec<u8>, String> {
    let selections = if params.select.is_empty() {
        Vec::new()
    } else {
        split_selections(&params.select)
    };
    render_value(
        input,
        &params.format,
        &params.view,
        &selections,
        params.value_only,
    )
}

/// `input.strip.len == 0`: every byte is a character `strip` removes.
fn strip_is_empty(value: &[u8]) -> bool {
    value.iter().all(|byte| is_strip_space(*byte as char))
}

/// `handleRender`: the `/render` route.
pub fn handle_render(method: &str, body: &[u8], query: &[u8]) -> HttpResponse {
    let input: Vec<u8> = match method {
        "POST" => {
            if body.len() > MAX_REQUEST_BODY_BYTES {
                return HttpResponse::json(
                    413,
                    error_body(
                        "request_too_large",
                        vec![("limit_bytes", JsonNode::int(MAX_REQUEST_BODY_BYTES as i64))],
                    ),
                );
            }
            body.to_vec()
        }
        "GET" => {
            let params = query_params(query);
            param(&params, "input").to_vec()
        }
        _ => {
            return HttpResponse::json(405, error_body("method_not_allowed", Vec::new()));
        }
    };
    if input.len() > MAX_REQUEST_BODY_BYTES {
        return HttpResponse::json(
            413,
            error_body(
                "input_too_large",
                vec![("limit_bytes", JsonNode::int(MAX_REQUEST_BODY_BYTES as i64))],
            ),
        );
    }
    if strip_is_empty(&input) {
        return HttpResponse::json(400, error_body("missing_input", Vec::new()));
    }
    let params = query_params(query);
    let render_params = parse_render_params(&params);
    let value = match parse_json(&input) {
        Ok(value) => value,
        Err(_) => return HttpResponse::json(400, error_body("invalid_json", Vec::new())),
    };
    // `handleRender` is not wrapped in `handleV1`'s try/except, so a render
    // failure would escape the handler; the server answers 500 instead of
    // letting it end the serve loop.
    match render_over_http(&value, &render_params) {
        Ok(output) => HttpResponse::rendered(&render_params.format, 200, output),
        Err(message) => internal_error(Some(&message)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_of(response: &HttpResponse) -> String {
        String::from_utf8_lossy(&response.body).into_owned()
    }

    #[test]
    fn decode_url_is_exact() {
        assert_eq!(
            decode_url(
                b"https%3A%2F%2Fwww.metal-archives.com%2Fbands%2FDeath%2F141",
                true
            ),
            b"https://www.metal-archives.com/bands/Death/141"
        );
        assert_eq!(decode_url(b"this+is+a+test", true), b"this is a test");
        assert_eq!(decode_url(b"this+is+a+test", false), b"this+is+a+test");
        assert_eq!(decode_url(b"abc%xyz", true), b"abc%xyz");
        assert_eq!(decode_url(b"%4", true), b"%4");
        assert_eq!(decode_url(b"%41", true), b"A");
        assert_eq!(decode_url(b"a%41", true), b"aA");
        assert_eq!(decode_url(b"%zz%20", true), b"%zz ");
    }

    #[test]
    fn query_params_split_and_decode() {
        let params = query_params(b"foo=1&bar=2=3&&a");
        assert_eq!(param(&params, "foo"), b"1");
        assert_eq!(param(&params, "bar"), b"2=3");
        assert_eq!(param(&params, "a"), b"");
        assert_eq!(param(&params, ""), b"");
        assert_eq!(param(&params, "missing"), b"");
        let duplicate = query_params(b"x=1&x=2");
        assert_eq!(param(&duplicate, "x"), b"2");
        // An empty query has no pairs; a stray separator still makes an empty one.
        assert!(query_params(b"").is_empty());
        assert_eq!(query_params(b"&").len(), 1);
    }

    #[test]
    fn render_params_defaults_and_value_truthiness() {
        let default = parse_render_params(&Params::new());
        assert_eq!(default.format, "json");
        assert_eq!(default.select, b"");
        assert_eq!(default.view, "canonical");
        assert!(!default.value_only);

        let params = query_params(b"format=jsonl&select=.a&view=compact&value=false");
        let parsed = parse_render_params(&params);
        assert_eq!(parsed.format, "jsonl");
        assert_eq!(parsed.select, b".a");
        assert_eq!(parsed.view, "compact");
        assert!(!parsed.value_only);

        for raw in ["0", "false"] {
            let params = query_params(format!("value={raw}").as_bytes());
            assert!(!parse_render_params(&params).value_only);
        }
        for raw in ["true", "1", "yes", "FALSE"] {
            let params = query_params(format!("value={raw}").as_bytes());
            assert!(parse_render_params(&params).value_only);
        }
    }

    #[test]
    fn selections_split_trim_and_drop_empties() {
        assert!(split_selections(b"").is_empty());
        assert_eq!(
            split_selections(b".a, .b ,,"),
            vec![".a".to_string(), ".b".to_string()]
        );
        assert!(split_selections(b", ,").is_empty());
    }

    #[test]
    fn render_get_and_post_agree() {
        let get = handle_render("GET", b"", b"input=%7B%22a%22%3A%201%7D");
        assert_eq!(get.status, 200);
        assert_eq!(body_of(&get), "{\n  \"a\": 1\n}\n");
        assert_eq!(get.content_type, "application/json; charset=utf-8");
        let post = handle_render("POST", b"{\"a\": 1}", b"");
        assert_eq!(body_of(&post), "{\n  \"a\": 1\n}\n");
    }

    #[test]
    fn render_errors_follow_the_check_order() {
        let missing = handle_render("GET", b"", b"");
        assert_eq!(missing.status, 400);
        assert_eq!(
            body_of(&missing),
            "{\"ok\":false,\"error\":\"missing_input\"}"
        );

        let blank = handle_render("POST", b"  \n\t", b"");
        assert_eq!(blank.status, 400);
        assert_eq!(
            body_of(&blank),
            "{\"ok\":false,\"error\":\"missing_input\"}"
        );

        let invalid = handle_render("POST", b"{", b"");
        assert_eq!(invalid.status, 400);
        assert_eq!(
            body_of(&invalid),
            "{\"ok\":false,\"error\":\"invalid_json\"}"
        );

        let wrong_method = handle_render("PUT", b"", b"input=%7B%7D");
        assert_eq!(wrong_method.status, 405);
        assert_eq!(
            body_of(&wrong_method),
            "{\"ok\":false,\"error\":\"method_not_allowed\"}"
        );

        // `input` over the body cap wins over the JSON parse.
        let big = handle_render(
            "GET",
            b"",
            format!("input={}", "x".repeat(MAX_REQUEST_BODY_BYTES + 1)).as_bytes(),
        );
        assert_eq!(big.status, 413);
        assert_eq!(
            body_of(&big),
            "{\"ok\":false,\"error\":\"input_too_large\",\"limit_bytes\":4194304}"
        );

        // A POST body over the cap is `request_too_large`, as the body check
        // comes first.
        let big_post = handle_render("POST", &vec![b'x'; MAX_REQUEST_BODY_BYTES + 1], b"");
        assert_eq!(big_post.status, 413);
        assert_eq!(
            body_of(&big_post),
            "{\"ok\":false,\"error\":\"request_too_large\",\"limit_bytes\":4194304}"
        );
    }

    #[test]
    fn render_formats_and_content_types() {
        let text = handle_render("GET", b"", b"input=%7B%22a%22%3A%201%7D&format=text");
        assert_eq!(text.content_type, "text/plain; charset=utf-8");
        let jsonl = handle_render("GET", b"", b"input=%7B%22a%22%3A%201%7D&format=jsonl");
        assert_eq!(jsonl.content_type, "application/json; charset=utf-8");
        assert_eq!(body_of(&jsonl), "{\"a\":1}\n");
        let select = handle_render(
            "GET",
            b"",
            b"input=%7B%22a%22%3A%20%7B%22b%22%3A%202%7D%7D&select=.a.b",
        );
        assert_eq!(body_of(&select), "2\n");
        // An unsupported format must not end the serve loop; the
        // port answers 500 internal_error instead.
        let bogus = handle_render("GET", b"", b"input=%7B%7D&format=bogus");
        assert_eq!(bogus.status, 500);
        assert_eq!(
            body_of(&bogus),
            "{\"ok\":false,\"error\":\"internal_error\",\"detail\":\"unsupported output format: bogus\"}"
        );
    }

    #[test]
    fn null_and_scalar_inputs_render() {
        assert_eq!(body_of(&handle_render("GET", b"", b"input=5")), "5\n");
        assert_eq!(
            body_of(&handle_render("GET", b"", b"input=%5B1%2C2%5D")),
            "[\n  1,\n  2\n]\n"
        );
        assert_eq!(
            body_of(&handle_render("GET", b"", b"input=%22hi%22&value=true")),
            "hi\n"
        );
    }
}
