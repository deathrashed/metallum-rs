//! Server: the runtime, the socket, the
//! routing and the request limits.

use std::collections::HashMap;
use std::convert::Infallible;

use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;

use super::args::get_opt;
use super::commands_search::parse_int_option;
use super::http_errors::{
    HttpResponse, MAX_QUERY_CHARS, MAX_REQUEST_BODY_BYTES, error_body, internal_error,
};
use super::http_render::handle_render;
use super::http_v1::handle_v1;
use super::node::JsonNode;

type ResponseBody = Full<Bytes>;

/// `handleRequest`: the query-length guard, then `/render`, `/v1` and the
/// `not_found` fallback.
pub fn route_request(
    method: &str,
    path: &[u8],
    query: &[u8],
    body: &[u8],
    base: &HashMap<String, String>,
) -> HttpResponse {
    if query.len() > MAX_QUERY_CHARS {
        return HttpResponse::json(
            414,
            error_body(
                "query_too_long",
                vec![("limit_chars", JsonNode::int(MAX_QUERY_CHARS as i64))],
            ),
        );
    }
    if path == b"/render" {
        return handle_render(method, body, query);
    }
    if path.starts_with(b"/v1/") {
        return handle_v1(method, path, body, query, base);
    }
    HttpResponse::json(
        404,
        error_body("not_found", vec![("path", JsonNode::string(path))]),
    )
}

/// Appends `data` to `buffer`, capping it at `MAX_REQUEST_BODY_BYTES + 1` (the
/// smallest length that can be "too large"). Returns whether the body ran over.
fn push_capped(buffer: &mut Vec<u8>, data: &[u8]) -> bool {
    if buffer.len() > MAX_REQUEST_BODY_BYTES {
        return true;
    }
    let room = MAX_REQUEST_BODY_BYTES + 1 - buffer.len();
    if data.len() > room {
        buffer.extend_from_slice(&data[..room]);
        return true;
    }
    buffer.extend_from_slice(data);
    false
}

/// Reads the whole request body, keeping at most `MAX_REQUEST_BODY_BYTES + 1`
/// bytes and draining the rest so the client's write completes.
async fn read_body(incoming: Incoming) -> Vec<u8> {
    let mut body = incoming;
    let mut buffer: Vec<u8> = Vec::new();
    let mut oversized = false;
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else { break };
        let Some(data) = frame.data_ref() else {
            continue;
        };
        if !oversized {
            oversized = push_capped(&mut buffer, data);
        }
    }
    buffer
}

fn to_response(response: HttpResponse) -> Response<ResponseBody> {
    let status = StatusCode::from_u16(response.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    match Response::builder()
        .status(status)
        .header("content-type", response.content_type)
        .body(Full::new(Bytes::from(response.body)))
    {
        Ok(response) => response,
        Err(_) => Response::new(Full::new(Bytes::new())),
    }
}

async fn answer(request: Request<Incoming>, base: &HashMap<String, String>) -> HttpResponse {
    let method = request.method().as_str().to_string();
    let path = request.uri().path().as_bytes().to_vec();
    let query = request.uri().query().unwrap_or("").as_bytes().to_vec();
    let body = read_body(request.into_body()).await;
    // The services block on `curl`; keep them off the async workers the way
    // the CLI runs them.
    let base = base.clone();
    match tokio::task::spawn_blocking(move || route_request(&method, &path, &query, &body, &base))
        .await
    {
        Ok(response) => response,
        Err(_) => internal_error(None),
    }
}

async fn serve(port: u16, base: HashMap<String, String>) {
    let address = format!("127.0.0.1:{port}");
    let listener = match TcpListener::bind(&address).await {
        Ok(listener) => listener,
        // `httpServer.listen` raising is caught by `runHttp`, which returns 0.
        Err(_) => return,
    };
    // `setControlCHook` closes the server; the port exits with 0 instead.
    tokio::spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            std::process::exit(0);
        }
    });
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(pair) => pair,
            Err(_) => return,
        };
        let base = base.clone();
        tokio::spawn(async move {
            let service = service_fn(move |request| {
                let base = base.clone();
                async move {
                    Ok::<Response<ResponseBody>, Infallible>(to_response(
                        answer(request, &base).await,
                    ))
                }
            });
            let _ = hyper::server::conn::http1::Builder::new()
                .keep_alive(false)
                .serve_connection(TokioIo::new(stream), service)
                .await;
        });
    }
}

/// `runHttp`: resolve the port (default 8731), then serve until killed. It
/// swallows every error here, so the port returns 0 whatever happens.
pub fn run_http(_args: &[String], options: &HashMap<String, String>) -> Result<i32, String> {
    let port_text = get_opt(options, "port", "8731");
    let port = match parse_int_option(&port_text) {
        Ok(value) => u16::try_from(value).unwrap_or(8731),
        Err(_) => 8731,
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return Ok(0),
    };
    runtime.block_on(serve(port, options.clone()));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body_of(response: &HttpResponse) -> String {
        String::from_utf8_lossy(&response.body).into_owned()
    }

    fn base() -> HashMap<String, String> {
        HashMap::new()
    }

    #[test]
    fn unknown_paths_and_the_query_cap() {
        let not_found = route_request("GET", b"/nope/x", b"", b"", &base());
        assert_eq!(not_found.status, 404);
        assert_eq!(
            body_of(&not_found),
            "{\"ok\":false,\"error\":\"not_found\",\"path\":\"/nope/x\"}"
        );
        assert_eq!(not_found.content_type, "application/json; charset=utf-8");

        // The cap is checked before routing, for every path.
        let long_query = format!("a={}", "x".repeat(MAX_QUERY_CHARS));
        let too_long = route_request("GET", b"/render", long_query.as_bytes(), b"", &base());
        assert_eq!(too_long.status, 414);
        assert_eq!(
            body_of(&too_long),
            "{\"ok\":false,\"error\":\"query_too_long\",\"limit_chars\":8192}"
        );

        let at_cap = format!("a={}", "x".repeat(MAX_QUERY_CHARS - 2));
        assert_eq!(at_cap.len(), MAX_QUERY_CHARS);
        assert_eq!(
            route_request("GET", b"/render", at_cap.as_bytes(), b"", &base()).status,
            400
        );
    }

    #[test]
    fn routes_render_and_v1() {
        let render = route_request("GET", b"/render", b"input=5", b"", &base());
        assert_eq!(render.status, 200);
        assert_eq!(body_of(&render), "5\n");

        let missing = route_request("GET", b"/v1/band", b"", b"", &base());
        assert_eq!(missing.status, 400);
        assert_eq!(
            body_of(&missing),
            "{\"ok\":false,\"error\":\"missing_id\",\"resource\":\"band\"}"
        );

        // `/v1` without the trailing slash is not the data API.
        let no_slash = route_request("GET", b"/v1", b"", b"", &base());
        assert_eq!(no_slash.status, 404);
        assert_eq!(
            body_of(&no_slash),
            "{\"ok\":false,\"error\":\"not_found\",\"path\":\"/v1\"}"
        );
    }

    #[test]
    fn body_cap_keeps_one_byte_over_the_limit() {
        let mut buffer = Vec::new();
        assert!(!push_capped(&mut buffer, b"abc"));
        assert_eq!(buffer, b"abc");

        // Exactly the cap is fine; one more byte is not.
        let mut full = Vec::new();
        assert!(!push_capped(&mut full, &vec![b'x'; MAX_REQUEST_BODY_BYTES]));
        assert_eq!(full.len(), MAX_REQUEST_BODY_BYTES);
        assert!(!push_capped(&mut full, b"y"));
        assert_eq!(full.len(), MAX_REQUEST_BODY_BYTES + 1);
        assert!(push_capped(&mut full, b"z"));
        assert_eq!(full.len(), MAX_REQUEST_BODY_BYTES + 1);
    }

    #[test]
    fn to_response_maps_status_and_content_type() {
        let response = to_response(HttpResponse::json(404, b"{}".to_vec()));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("application/json; charset=utf-8")
        );
        let text = to_response(HttpResponse::rendered("text", 200, b"hi".to_vec()));
        assert_eq!(
            text.headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("text/plain; charset=utf-8")
        );
        let invalid = to_response(HttpResponse::json(1000, Vec::new()));
        assert_eq!(invalid.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
