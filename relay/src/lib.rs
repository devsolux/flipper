//! Stateless, single-device MCP relay. It never interprets or executes tools.
use axum::{
    Json, Router,
    body::Bytes,
    extract::ws::{Message, WebSocket},
    extract::{DefaultBodyLimit, Request, State, WebSocketUpgrade},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use flipper_mcp::{
    MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES,
    mcp::{
        jsonrpc::{
            DEVICE_BUSY, DEVICE_UNAVAILABLE, OUTCOME_UNKNOWN, PARSE_ERROR, RpcError,
            SERVER_STOPPED, parse_request,
        },
        protocol::{Headers, check_http},
    },
    security::{authorized, validate_token},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot, watch};
use uuid::Uuid;

#[cfg(all(feature = "tray", target_os = "macos"))]
pub mod about;
#[cfg(all(test, feature = "tray", target_os = "macos"))]
mod changelog;
pub mod i18n;
#[cfg(all(feature = "tray", target_os = "macos"))]
pub mod notes;
pub mod service;

/// Product name shown to people (tray, logs, release titles).
pub const APP_NAME: &str = "Flipper MCP";
/// Reverse-DNS identifier: tray ID, macOS code-signing identifier and launchd label prefix.
pub const APP_ID: &str = "com.devsolux.flipper";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
/// The board pings every 20 seconds. A board that lost power or WiFi never closes its connection,
/// and without this limit it would block its own reconnection.
const DEVICE_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

pub struct Config {
    pub client_token: String,
    pub device_token: String,
    pub device_id: String,
}
impl Config {
    pub fn validate(&self) -> anyhow::Result<()> {
        validate_token(&self.client_token)?;
        validate_token(&self.device_token)?;
        anyhow::ensure!(
            self.client_token != self.device_token,
            i18n::Message::TokensEqual
        );
        anyhow::ensure!(
            !self.device_id.is_empty()
                && self.device_id.len() <= 63
                && self
                    .device_id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !self.device_id.starts_with('-')
                && !self.device_id.ends_with('-'),
            i18n::Message::DeviceIdInvalid
        );
        Ok(())
    }
}
struct Device {
    generation: Uuid,
    outgoing: mpsc::Sender<Message>,
    close: watch::Sender<bool>,
}
struct Pending {
    generation: Uuid,
    internal_id: String,
    original_id: Value,
    reply: oneshot::Sender<Value>,
}
#[derive(Default)]
struct Inner {
    device: Option<Device>,
    pending: Option<Pending>,
    /// Set once a stop begins: no new request is admitted and no device may connect.
    closed: bool,
}
pub struct AppState {
    config: Config,
    inner: Mutex<Inner>,
    idle_timeout: Duration,
}
impl AppState {
    pub fn new(config: Config) -> anyhow::Result<Arc<Self>> {
        config.validate()?;
        Ok(Arc::new(Self {
            config,
            inner: Mutex::new(Inner::default()),
            idle_timeout: DEVICE_IDLE_TIMEOUT,
        }))
    }
    fn disconnect(&self, generation: Uuid) {
        let mut inner = self.inner.lock().unwrap();
        if inner
            .device
            .as_ref()
            .is_some_and(|d| d.generation == generation)
            && let Some(device) = inner.device.take()
        {
            let _ = device.close.send(true);
        }
        if inner
            .pending
            .as_ref()
            .is_some_and(|p| p.generation == generation)
        {
            inner.pending.take(); // Wake the HTTP waiter with channel-closed.
        }
    }
    /// Stop admitting requests and device sessions. An admitted request keeps running.
    fn close(&self) {
        self.inner.lock().unwrap().closed = true;
    }
    fn is_idle(&self) -> bool {
        self.inner.lock().unwrap().pending.is_none()
    }
    /// Close the tunnel. A request still pending wakes with "outcome unknown"; nothing is retried.
    fn disconnect_device(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.pending.take();
        if let Some(device) = inner.device.take() {
            let _ = device.close.send(true);
        }
    }
    fn complete(&self, generation: Uuid, body: &str) -> anyhow::Result<()> {
        anyhow::ensure!(body.len() <= MAX_RESPONSE_BYTES, "Oversized response");
        let mut response: Value = serde_json::from_str(body)?;
        anyhow::ensure!(
            response.is_object()
                && response["jsonrpc"] == "2.0"
                && response.get("method").is_none()
                && (response.get("result").is_some() ^ response.get("error").is_some()),
            "Invalid response"
        );
        if let Some(error) = response.get("error") {
            anyhow::ensure!(
                error["code"].as_i64().is_some() && error["message"].as_str().is_some(),
                "Invalid error"
            );
        }
        let mut inner = self.inner.lock().unwrap();
        let matches = inner.pending.as_ref().is_some_and(|pending| {
            pending.generation == generation
                && response["id"].as_str() == Some(pending.internal_id.as_str())
        });
        if matches {
            let pending = inner.pending.take().unwrap();
            response["id"] = pending.original_id; // Preserve string IDs vs integer IDs exactly.
            let _ = pending.reply.send(response);
        }
        Ok(()) // An obsolete response can never satisfy a newer request.
    }
}
/// Cancellation/timeout cleanup. No pending entries or ambiguous device session survive.
struct PendingGuard {
    state: Arc<AppState>,
    generation: Uuid,
    id: String,
}
impl Drop for PendingGuard {
    fn drop(&mut self) {
        let mut inner = self.state.inner.lock().unwrap();
        if inner
            .pending
            .as_ref()
            .is_some_and(|p| p.generation == self.generation && p.internal_id == self.id)
        {
            inner.pending.take();
            if inner
                .device
                .as_ref()
                .is_some_and(|d| d.generation == self.generation)
                && let Some(device) = inner.device.take()
            {
                let _ = device.close.send(true);
            }
        }
    }
}
pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route(
            "/mcp",
            post(proxy).get(|| async { (StatusCode::METHOD_NOT_ALLOWED, [("allow", "POST")]) }),
        )
        .route("/health", get(health))
        .route("/tunnel", get(tunnel))
        .layer(DefaultBodyLimit::max(MAX_REQUEST_BYTES))
        .layer(middleware::from_fn_with_state(state.clone(), authenticate))
        .with_state(state)
}
async fn authenticate(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    if request.headers().contains_key("origin") {
        return StatusCode::FORBIDDEN.into_response();
    }
    // Reject duplicate credentials rather than choose an arbitrary header.
    let headers = request.headers();
    let token = if request.uri().path() == "/tunnel" {
        &state.config.device_token
    } else {
        &state.config.client_token
    };
    if headers.get_all("authorization").iter().count() != 1
        || !authorized(
            headers.get("authorization").and_then(|v| v.to_str().ok()),
            token,
        )
    {
        return (
            StatusCode::UNAUTHORIZED,
            [("www-authenticate", "Bearer realm=\"flipper-mcp\"")],
        )
            .into_response();
    }
    next.run(request).await
}
async fn health(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(
        json!({"service":"flipper-mcp-relay", "version":env!("CARGO_PKG_VERSION"),
        "deviceConnected":state.inner.lock().unwrap().device.is_some()}),
    )
}
fn failure(status: StatusCode, id: Value, code: i32, message: &str) -> Response {
    let error = RpcError::new(Some(&id), code, message);
    (status, Json(error.to_json())).into_response()
}
fn rejected(error: RpcError) -> Response {
    let status = StatusCode::from_u16(error.http_status()).unwrap_or(StatusCode::BAD_REQUEST);
    (status, Json(error.to_json())).into_response()
}
async fn proxy(State(state): State<Arc<AppState>>, headers: HeaderMap, bytes: Bytes) -> Response {
    if !headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| {
            s.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
    {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let body = match std::str::from_utf8(&bytes) {
        Ok(body) => body,
        Err(_) => return rejected(RpcError::new(None, PARSE_ERROR, "Invalid UTF-8")),
    };
    let mut request = match parse_request(body) {
        Ok(request) => request,
        Err(error) => return rejected(error),
    };
    let Some(original_id) = request.id.clone() else {
        // MCP defines no client notification over HTTP; none is forwarded or acted on.
        return StatusCode::ACCEPTED.into_response();
    };
    // The board never sees these headers, so only the relay can compare them with the body.
    let mcp_headers = Headers::read(|name| {
        let mut values = headers.get_all(name).iter();
        let value = values.next()?.to_str().ok()?;
        values.next().is_none().then_some(value)
    });
    if let Err(error) = check_http(&request, &mcp_headers) {
        return rejected(error);
    }
    let internal_id = Uuid::new_v4().to_string();
    request.id = Some(Value::String(internal_id.clone()));
    let encoded = match serde_json::to_string(&request) {
        Ok(encoded) if encoded.len() <= MAX_REQUEST_BYTES => encoded,
        _ => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
    };
    let (reply, mut receive) = oneshot::channel();
    let generation;
    {
        let mut inner = state.inner.lock().unwrap();
        if inner.closed {
            return failure(
                StatusCode::SERVICE_UNAVAILABLE,
                original_id,
                SERVER_STOPPED,
                "Relay is stopping; operation was not queued",
            );
        }
        if inner.pending.is_some() {
            return failure(
                StatusCode::CONFLICT,
                original_id,
                DEVICE_BUSY,
                "Device busy; operation was not queued",
            );
        }
        let Some(device) = &inner.device else {
            return failure(
                StatusCode::SERVICE_UNAVAILABLE,
                original_id,
                DEVICE_UNAVAILABLE,
                "Device offline",
            );
        };
        generation = device.generation;
        let outgoing = device.outgoing.clone();
        // Register BEFORE send. A fast device response must always find its waiter.
        inner.pending = Some(Pending {
            generation,
            internal_id: internal_id.clone(),
            original_id: original_id.clone(),
            reply,
        });
        if outgoing.try_send(Message::Text(encoded.into())).is_err() {
            inner.pending.take();
            if let Some(device) = inner.device.take() {
                let _ = device.close.send(true);
            }
            return failure(
                StatusCode::SERVICE_UNAVAILABLE,
                original_id,
                DEVICE_UNAVAILABLE,
                "Device unavailable; outcome unknown",
            );
        }
    }
    let _guard = PendingGuard {
        state: state.clone(),
        generation,
        id: internal_id,
    };
    // Borrow the receiver so it outlives `_guard`: on timeout or disconnect the guard must
    // quarantine the tunnel before the reply channel closes (edition-2024 drop order).
    let outcome = tokio::time::timeout(REQUEST_TIMEOUT, &mut receive).await;
    match outcome {
        Ok(Ok(response)) => Json(response).into_response(),
        Ok(Err(_)) => failure(
            StatusCode::BAD_GATEWAY,
            original_id,
            OUTCOME_UNKNOWN,
            "Device disconnected; operation outcome unknown; no retry performed",
        ),
        Err(_) => failure(
            StatusCode::GATEWAY_TIMEOUT,
            original_id,
            OUTCOME_UNKNOWN,
            "Device timed out; operation outcome unknown; no retry performed",
        ),
    }
}
async fn tunnel(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if headers.get_all("x-device-id").iter().count() != 1
        || headers.get("x-device-id").and_then(|v| v.to_str().ok())
            != Some(state.config.device_id.as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    ws.max_message_size(MAX_RESPONSE_BYTES)
        .max_frame_size(MAX_RESPONSE_BYTES)
        .write_buffer_size(0)
        .max_write_buffer_size(MAX_RESPONSE_BYTES * 2)
        .on_upgrade(move |socket| device_session(state, socket))
}
async fn device_session(state: Arc<AppState>, socket: WebSocket) {
    let generation = Uuid::new_v4();
    let (outgoing, mut outgoing_rx) = mpsc::channel(1);
    let (close, mut closed) = watch::channel(false);
    {
        let mut inner = state.inner.lock().unwrap();
        if inner.closed || inner.device.is_some() {
            return;
        } // One device, no silent takeover, and none while stopping.
        inner.device = Some(Device {
            generation,
            outgoing,
            close,
        });
    }
    let (mut sink, mut stream) = socket.split();
    let idle = tokio::time::sleep(state.idle_timeout);
    tokio::pin!(idle);
    loop {
        tokio::select! {
            _ = closed.changed() => break,
            () = &mut idle => break,
            message = outgoing_rx.recv() => {
                let Some(message) = message else { break; };
                if !matches!(tokio::time::timeout(Duration::from_secs(10), sink.send(message)).await, Ok(Ok(()))) { break; }
            }
            message = stream.next() => {
                // Only received frames count: sending into a dead connection can succeed for minutes.
                idle.as_mut().reset(tokio::time::Instant::now() + state.idle_timeout);
                match message {
                    Some(Ok(Message::Text(body))) => if state.complete(generation, &body).is_err() { break; },
                    Some(Ok(Message::Ping(body))) => {
                        if !matches!(tokio::time::timeout(Duration::from_secs(5), sink.send(Message::Pong(body))).await, Ok(Ok(()))) { break; }
                    }
                    Some(Ok(Message::Pong(_))) => {},
                    _ => break,
                }
            }
        }
    }
    state.disconnect(generation);
    // Dropping the socket closes the channel. Never wait indefinitely for peer shutdown.
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use flipper_mcp::{
        PROTOCOL_VERSION, log_buffer::LogBuffer, mcp::McpServer, security::ToolPolicy,
        uart::FlipperProtocol,
    };
    use tower::ServiceExt;
    fn state() -> Arc<AppState> {
        AppState::new(Config {
            client_token: "a".repeat(64),
            device_token: "b".repeat(64),
            device_id: "flipper-mcp".into(),
        })
        .unwrap()
    }
    /// A complete MCP request; `replace` overrides a header, or removes it if the value is empty.
    fn mcp_request(id: Value, method: &str, name: &str, replace: &[(&str, &str)]) -> Request<Body> {
        let body = json!({"jsonrpc":"2.0", "id":id, "method":method, "params":{"name":name, "_meta":{
            "io.modelcontextprotocol/protocolVersion":PROTOCOL_VERSION,
            "io.modelcontextprotocol/clientCapabilities":{}}}});
        let mut request = Request::post("/mcp")
            .body(Body::from(body.to_string()))
            .unwrap();
        let authorization = format!("Bearer {}", "a".repeat(64));
        let defaults = [
            ("authorization", authorization.as_str()),
            ("content-type", "application/json"),
            ("mcp-protocol-version", PROTOCOL_VERSION),
            ("mcp-method", method),
            ("mcp-name", name),
        ];
        for (header, value) in defaults.iter().chain(replace) {
            let header = axum::http::HeaderName::from_bytes(header.as_bytes()).unwrap();
            request.headers_mut().remove(&header);
            if !value.is_empty() {
                request.headers_mut().insert(header, value.parse().unwrap());
            }
        }
        request
    }
    async fn json_body(response: Response) -> Value {
        let body = to_bytes(response.into_body(), MAX_RESPONSE_BYTES).await;
        serde_json::from_slice(&body.unwrap()).unwrap()
    }
    #[tokio::test]
    async fn health_requires_token_and_rejects_origins() {
        let app = router(state());
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .header("authorization", format!("Bearer {}", "a".repeat(64)))
                    .header("origin", "https://untrusted.invalid")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    #[tokio::test]
    async fn notifications_never_require_or_execute_on_device() {
        let response = router(state()).oneshot(Request::builder().method("POST").uri("/mcp")
            .header("authorization", format!("Bearer {}", "a".repeat(64)))
            .header("content-type", "application/json").header("mcp-protocol-version", PROTOCOL_VERSION)
            .body(Body::from(r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"system_poweroff"}}"#)).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert!(
            to_bytes(response.into_body(), 128)
                .await
                .unwrap()
                .is_empty()
        );
    }
    #[tokio::test]
    async fn restores_id_types_and_cleans_cancelled_requests() {
        for original_id in [json!(7), json!("7")] {
            let state = state();
            let generation = Uuid::new_v4();
            let (reply, rx) = oneshot::channel();
            state.inner.lock().unwrap().pending = Some(Pending {
                generation,
                internal_id: "unique".into(),
                original_id: original_id.clone(),
                reply,
            });
            state
                .complete(generation, r#"{"jsonrpc":"2.0","id":"stale","result":{}}"#)
                .unwrap();
            assert!(state.inner.lock().unwrap().pending.is_some());
            state
                .complete(generation, r#"{"jsonrpc":"2.0","id":"unique","result":{}}"#)
                .unwrap();
            assert_eq!(rx.await.unwrap()["id"], original_id);
        }
        let state = state();
        let generation = Uuid::new_v4();
        let (outgoing, _rx) = mpsc::channel(1);
        let (close, closed) = watch::channel(false);
        let (reply, _response) = oneshot::channel();
        {
            let mut inner = state.inner.lock().unwrap();
            inner.device = Some(Device {
                generation,
                outgoing,
                close,
            });
            inner.pending = Some(Pending {
                generation,
                internal_id: "cancel".into(),
                original_id: json!(1),
                reply,
            });
        }
        drop(PendingGuard {
            state: state.clone(),
            generation,
            id: "cancel".into(),
        });
        assert!(state.inner.lock().unwrap().pending.is_none());
        assert!(state.inner.lock().unwrap().device.is_none());
        assert!(*closed.borrow());
    }
    #[tokio::test]
    async fn closed_relay_queues_nothing_and_drops_the_tunnel() {
        let state = state();
        let (outgoing, mut sent) = mpsc::channel(1);
        let (close, closed) = watch::channel(false);
        let generation = Uuid::new_v4();
        state.inner.lock().unwrap().device = Some(Device {
            generation,
            outgoing,
            close,
        });
        state.close();
        let response = router(state.clone())
            .oneshot(mcp_request(json!(3), "tools/list", "", &[]))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = json_body(response).await;
        assert_eq!(body["id"], 3);
        assert!(sent.try_recv().is_err(), "nothing reaches the device");
        let (reply, response) = oneshot::channel();
        state.inner.lock().unwrap().pending = Some(Pending {
            generation,
            internal_id: "late".into(),
            original_id: json!(4),
            reply,
        });
        assert!(!state.is_idle());
        state.disconnect_device();
        assert!(state.is_idle());
        assert!(state.inner.lock().unwrap().device.is_none());
        assert!(*closed.borrow());
        assert!(
            response.await.is_err(),
            "the waiter learns the outcome is unknown"
        );
    }
    #[tokio::test]
    async fn requests_are_checked_against_their_headers_and_reach_the_board_intact() {
        struct Flipper;
        impl FlipperProtocol for Flipper {
            fn execute_command(&mut self, _: &str) -> anyhow::Result<String> {
                Ok("device result".into())
            }
            fn write_file(&mut self, _: &str, _: &str) -> anyhow::Result<()> {
                Ok(())
            }
        }
        let state = state();
        let (outgoing, mut sent) = mpsc::channel(1);
        let (close, _closed) = watch::channel(false);
        let generation = Uuid::new_v4();
        state.inner.lock().unwrap().device = Some(Device {
            generation,
            outgoing,
            close,
        });
        let app = router(state.clone());
        let call = |replace: &[(&str, &str)]| {
            let request = mcp_request(json!(9), "tools/call", "system_uptime", replace);
            app.clone().oneshot(request)
        };
        for (replace, code) in [
            (("mcp-protocol-version", ""), -32020),
            (("mcp-protocol-version", "2025-11-25"), -32020),
            (("mcp-method", ""), -32020),
            (("mcp-method", "tools/list"), -32020),
            (("mcp-name", ""), -32020),
            (("mcp-name", "system_free"), -32020),
        ] {
            let response = call(&[replace]).await.unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{replace:?}");
            let body = json_body(response).await;
            assert_eq!(body["error"]["code"], code, "{body}");
            assert_eq!(body["id"], 9);
        }
        // A repeated header has no single value that could match the body.
        let mut repeated = mcp_request(json!(9), "tools/call", "system_uptime", &[]);
        let name = "system_uptime".parse().unwrap();
        repeated.headers_mut().append("mcp-name", name);
        let response = app.clone().oneshot(repeated).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let removed = mcp_request(json!(9), "ping", "", &[]);
        let response = app.clone().oneshot(removed).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(json_body(response).await["error"]["code"], -32601);
        assert!(sent.try_recv().is_err(), "nothing reaches the device");

        let flipper = Arc::new(Mutex::new(Flipper));
        let log = Arc::new(LogBuffer::new());
        let board = McpServer::new(flipper, log, ToolPolicy::default()).unwrap();
        board.set_enabled(true);
        let answer = async {
            let Some(Message::Text(request)) = sent.recv().await else {
                panic!("the relay forwards one text message");
            };
            let mut reply = Vec::new();
            assert!(
                board
                    .handle_request_streaming(&request, &mut reply)
                    .unwrap()
            );
            let reply = String::from_utf8(reply).unwrap();
            state.complete(generation, &reply).unwrap();
        };
        let (response, ()) = tokio::join!(call(&[]), answer);
        let response = response.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = json_body(response).await;
        assert_eq!(body["id"], 9);
        assert_eq!(body["result"]["resultType"], "complete");
        assert_eq!(body["result"]["content"][0]["text"], "device result");
    }
    #[tokio::test]
    async fn silent_device_is_dropped_and_can_reconnect() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::{TcpListener, TcpStream},
            time::{Instant, sleep},
        };
        let idle_timeout = Duration::from_millis(600);
        let mut state = Arc::into_inner(state()).unwrap();
        state.idle_timeout = idle_timeout;
        let state = Arc::new(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(axum::serve(listener, router(state.clone())).into_future());
        let connected = || state.inner.lock().unwrap().device.is_some();
        let connect = async || {
            let mut socket = TcpStream::connect(address).await.unwrap();
            let request = format!(
                "GET /tunnel HTTP/1.1\r\nHost: relay.test\r\nConnection: Upgrade\r\n\
                 Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
                 Sec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\n\
                 Authorization: Bearer {}\r\nX-Device-ID: flipper-mcp\r\n\r\n",
                "b".repeat(64)
            );
            socket.write_all(request.as_bytes()).await.unwrap();
            let mut reply = [0; 512];
            let size = socket.read(&mut reply).await.unwrap();
            assert!(reply[..size].starts_with(b"HTTP/1.1 101 "));
            while !connected() {
                sleep(Duration::from_millis(5)).await;
            }
            socket
        };
        let mut board = connect().await;
        // Masked, empty ping frames keep the session open past the limit.
        let started = Instant::now();
        while started.elapsed() < idle_timeout * 2 {
            board.write_all(&[0x89, 0x80, 0, 0, 0, 0]).await.unwrap();
            sleep(idle_timeout / 6).await;
            assert!(connected());
        }
        // The socket stays open but silent, as after a power loss.
        tokio::time::timeout(idle_timeout * 5, async {
            while connected() {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("a silent device is disconnected");
        let _reconnected = connect().await;
        drop(board);
        server.abort();
    }
    #[test]
    fn device_ids_follow_the_board_rules() {
        for (device_id, valid) in [
            ("flipper-mcp", true),
            ("-flipper", false),
            ("flipper-", false),
            ("Flipper", false),
            ("", false),
        ] {
            let config = Config {
                client_token: "a".repeat(64),
                device_token: "b".repeat(64),
                device_id: device_id.into(),
            };
            assert_eq!(config.validate().is_ok(), valid, "{device_id:?}");
        }
    }
    #[test]
    fn old_disconnect_does_not_remove_new_connection() {
        let state = state();
        let (outgoing, _) = mpsc::channel(1);
        let (close, _) = watch::channel(false);
        state.inner.lock().unwrap().device = Some(Device {
            generation: Uuid::new_v4(),
            outgoing,
            close,
        });
        state.disconnect(Uuid::new_v4());
        assert!(state.inner.lock().unwrap().device.is_some());
    }
}
