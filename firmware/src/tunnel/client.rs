//! One authenticated, outbound WSS connection. No inbound remote shell.
use crate::{
    MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES,
    mcp::{McpServer, jsonrpc::parse_request},
    retry::Backoff,
    security::{refuse_redirect, validate_token},
};
use anyhow::{Result, ensure};
use esp_idf_svc::{
    sys,
    ws::client::{EspWebSocketClient, EspWebSocketClientConfig, WebSocketEventType},
};
use std::{
    ffi::{c_char, c_int},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// DNS, TCP, TLS and the upgrade each have their own shorter timeout; this bounds the total.
const CONNECT_DEADLINE: Duration = Duration::from_secs(60);

/// The WebSocket component follows redirects and has no setting against it: it would send the access
/// token to any address that the answer names, also without TLS. The linker puts this function in
/// the place of the one that the component connects with (`--wrap` in `build.rs`).
#[unsafe(no_mangle)]
unsafe extern "C" fn __wrap_esp_transport_connect(
    transport: sys::esp_transport_handle_t,
    host: *const c_char,
    port: c_int,
    timeout_ms: c_int,
) -> c_int {
    unsafe extern "C" {
        fn __real_esp_transport_connect(
            transport: sys::esp_transport_handle_t,
            host: *const c_char,
            port: c_int,
            timeout_ms: c_int,
        ) -> c_int;
    }
    // SAFETY: the caller's arguments go unchanged to the function that they are meant for.
    refuse_redirect(unsafe { __real_esp_transport_connect(transport, host, port, timeout_ms) })
}

pub fn start_tunnel(
    url: String,
    token: String,
    device: String,
    server: Arc<McpServer>,
    connected: Arc<AtomicBool>,
) -> Result<()> {
    ensure!(url.starts_with("wss://"), "TLS relay required");
    validate_token(&token)?;
    ensure!(
        device
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
        "Invalid device name"
    );
    // When it cannot send the upgrade request, this transport logs all of it, with the token.
    // SAFETY: the tag is a static C string.
    unsafe { sys::esp_log_level_set(c"transport_ws".as_ptr(), sys::esp_log_level_t_ESP_LOG_NONE) };
    thread::Builder::new()
        .name("mcp-relay".into())
        .stack_size(12 * 1024)
        .spawn(move || {
            let mut backoff = Backoff::default();
            loop {
                let started = Instant::now();
                let _ = run_session(&url, &token, &device, &server, &connected);
                connected.store(false, Ordering::Release);
                // Back off after clean closes too; never busy-loop against an unavailable relay.
                thread::sleep(backoff.after(started.elapsed()));
            }
        })?;
    Ok(())
}
fn run_session(
    url: &str,
    token: &str,
    device: &str,
    server: &Arc<McpServer>,
    connected: &Arc<AtomicBool>,
) -> Result<()> {
    let (tx, rx) = mpsc::sync_channel::<String>(1);
    let failed = Arc::new(AtomicBool::new(false));
    let callback_failed = failed.clone();
    let callback_connected = connected.clone();
    let headers = format!("Authorization: Bearer {token}\r\nX-Device-ID: {device}\r\n");
    let config = EspWebSocketClientConfig {
        disable_auto_reconnect: true,
        headers: Some(&headers),
        buffer_size: MAX_REQUEST_BYTES + 1,
        network_timeout_ms: Duration::from_secs(10),
        ping_interval_sec: Duration::from_secs(20),
        pingpong_timeout_sec: Duration::from_secs(10),
        // Never skip certificate or hostname validation.
        crt_bundle_attach: Some(sys::esp_crt_bundle_attach),
        ..Default::default()
    };
    let mut client =
        EspWebSocketClient::new(url, &config, Duration::from_secs(10), move |event| {
            match event {
                Ok(event) => match &event.event_type {
                    WebSocketEventType::Connected => {
                        callback_connected.store(true, Ordering::Release)
                    }
                    WebSocketEventType::Text(message) => {
                        // Accept only a complete bounded text delivered in one event. Chunks are
                        // never reassembled: a chunk of a larger or peer-fragmented message or
                        // invalid UTF-8 closes this session. The JSON is checked below, because
                        // the task that calls this has a stack of only 4 KiB.
                        let accepted = match message.complete_str() {
                            Some(Ok(text)) => {
                                text.len() <= MAX_REQUEST_BYTES
                                    && tx.try_send(text.to_string()).is_ok()
                            }
                            _ => false,
                        };
                        if !accepted {
                            callback_failed.store(true, Ordering::Release);
                        }
                    }
                    WebSocketEventType::Disconnected
                    | WebSocketEventType::Closed
                    | WebSocketEventType::Close(_) => {
                        callback_connected.store(false, Ordering::Release);
                        callback_failed.store(true, Ordering::Release);
                    }
                    WebSocketEventType::Binary(_) => callback_failed.store(true, Ordering::Release),
                    _ => {} // SDK sends ping/pong itself; send(FrameType::Ping) is unsupported.
                },
                // The bindings report events they do not know as ESP_ERR_INVALID_ARG. The
                // component sends such lifecycle events (BEGIN) before the connection is up;
                // they carry no data. Once connected, every error ends the session.
                Err(error)
                    if error.0.code() == sys::ESP_ERR_INVALID_ARG
                        && !callback_connected.load(Ordering::Acquire) => {}
                Err(_) => callback_failed.store(true, Ordering::Release),
            }
        })?;
    let deadline = Instant::now() + CONNECT_DEADLINE;
    while !failed.load(Ordering::Acquire) {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(body) => {
                // The relay forwards only requests that passed the same check.
                ensure!(parse_request(&body).is_ok(), "malformed request");
                let mut response = Vec::new();
                if server.handle_request_streaming(&body, &mut response)? {
                    ensure!(
                        response.len() <= MAX_RESPONSE_BYTES,
                        "response exceeds tunnel limit"
                    );
                    client.send(esp_idf_svc::ws::FrameType::Text(false), &response)?;
                }
            }
            // A client that cannot start may report nothing but lifecycle events.
            Err(mpsc::RecvTimeoutError::Timeout) => ensure!(
                connected.load(Ordering::Acquire) || Instant::now() < deadline,
                "relay connection timed out"
            ),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    connected.store(false, Ordering::Release);
    Ok(())
}
