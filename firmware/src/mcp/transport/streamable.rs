use crate::{
    MAX_REQUEST_BYTES, VERSION,
    mcp::{
        McpServer,
        jsonrpc::{self, RpcError},
        protocol,
        server::write_error,
    },
    security,
};
use anyhow::{Context, Result};
use esp_idf_svc::http::Method;
use esp_idf_svc::http::server::{Configuration, EspHttpConnection, EspHttpServer, Request};
use esp_idf_svc::io::Write;
use std::sync::Arc;

const JSON_HEADERS: &[(&str, &str)] = &[
    ("Content-Type", "application/json"),
    ("Cache-Control", "no-store"),
];
struct StdIoWriter<W>(W);
impl<W: Write> std::io::Write for StdIoWriter<W>
where
    W::Error: std::fmt::Display,
{
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .write(bytes)
            .map_err(|error| std::io::Error::other(error.to_string()))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0
            .flush()
            .map_err(|error| std::io::Error::other(error.to_string()))
    }
}
fn reject(request: Request<&mut EspHttpConnection<'_>>, error: &RpcError) -> Result<()> {
    let (status, reason) = match error.http_status() {
        404 => (404, "Not Found"),
        status => (status, "Bad Request"),
    };
    let response = request.into_response(status, Some(reason), JSON_HEADERS)?;
    write_error(&mut StdIoWriter(response), error)?;
    Ok(())
}
pub fn start_http_server(server: Arc<McpServer>, token: String) -> Result<EspHttpServer<'static>> {
    security::validate_token(&token)?;
    let configuration = Configuration {
        http_port: 8080,
        stack_size: 10240,
        max_uri_handlers: 4,
        ..Default::default()
    };
    let mut http = EspHttpServer::new(&configuration).context("HTTP initialization failed")?;
    let post_token = token.clone();
    let post_server = server.clone();
    http.fn_handler::<anyhow::Error, _>("/mcp", Method::Post, move |mut request| {
        if !security::allowed_origin(request.header("Origin")) {
            request.into_response(403, Some("Forbidden"), JSON_HEADERS)?;
            return Ok(());
        }
        if !security::authorized(request.header("Authorization"), &post_token) {
            request.into_response(401, Some("Unauthorized"), &[("WWW-Authenticate", "Bearer")])?;
            return Ok(());
        }
        if !request.header("Content-Type").is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
        }) {
            request.into_response(415, Some("Unsupported Media Type"), JSON_HEADERS)?;
            return Ok(());
        }
        let headers = protocol::Headers::read(|name| request.header(name));
        let mut body = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let count = request
                .read(&mut chunk)
                .map_err(|error| anyhow::anyhow!("HTTP read failed: {error}"))?;
            if count == 0 {
                break;
            }
            if body.len() + count > MAX_REQUEST_BYTES {
                request.into_response(413, Some("Payload Too Large"), JSON_HEADERS)?;
                return Ok(());
            }
            body.extend_from_slice(&chunk[..count]);
        }
        let body = match std::str::from_utf8(&body) {
            Ok(body) => body,
            Err(_) => {
                request.into_response(400, Some("Invalid UTF-8"), JSON_HEADERS)?;
                return Ok(());
            }
        };
        let parsed = match jsonrpc::parse_request(body) {
            Ok(parsed) => parsed,
            Err(error) => {
                return reject(request, &error);
            }
        };
        if parsed.id.is_none() {
            // MCP defines no client notification over HTTP; none is ever acted on.
            request.into_response(202, Some("Accepted"), &[])?;
            return Ok(());
        }
        if let Err(error) = protocol::check_http(&parsed, &headers) {
            return reject(request, &error);
        }
        let response = request.into_response(200, Some("OK"), JSON_HEADERS)?;
        post_server.handle_parsed(parsed, &mut StdIoWriter(response))?;
        Ok(())
    })?;
    let get_token = token.clone();
    http.fn_handler::<anyhow::Error, _>("/mcp", Method::Get, move |request| {
        let status = if !security::allowed_origin(request.header("Origin")) {
            403
        } else if !security::authorized(request.header("Authorization"), &get_token) {
            401
        } else {
            405
        };
        request.into_response(status, None, &[("Allow", "POST")])?;
        Ok(())
    })?;
    http.fn_handler::<anyhow::Error, _>("/health", Method::Get, move |request| {
        if !security::allowed_origin(request.header("Origin")) {
            request.into_response(403, None, JSON_HEADERS)?; return Ok(());
        }
        if !security::authorized(request.header("Authorization"), &token) {
            request.into_response(401, None, JSON_HEADERS)?; return Ok(());
        }
        let mut response = request.into_response(200, Some("OK"), JSON_HEADERS)?;
        response.write_all(serde_json::json!({"status":"ok", "service":"flipper-mcp", "version":VERSION, "enabled":server.is_enabled()}).to_string().as_bytes())?;
        Ok(())
    })?;
    Ok(http)
}
