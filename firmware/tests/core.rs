use anyhow::Result;
use flipper_mcp::{
    config::Settings,
    log_buffer::LogBuffer,
    marauder::{LineIo, MarauderAdapter, MarauderDevice, parse_protocol_info},
    mcp::{
        McpServer,
        jsonrpc::parse_request,
        protocol::{Headers, check_http},
    },
    modules::{builtin, registry::ModuleRegistry},
    retry::Backoff,
    security::{self, ToolPolicy},
    uart::{
        FlipperProtocol,
        framing::{self, LineDecoder, MAX_LINE_BYTES},
    },
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

struct MockFlipper(Arc<AtomicUsize>);
impl FlipperProtocol for MockFlipper {
    fn execute_command(&mut self, _: &str) -> Result<String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok("device result".into())
    }
    fn write_file(&mut self, _: &str, _: &str) -> Result<()> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}
fn fixture(policy: ToolPolicy) -> (McpServer, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let protocol: Arc<Mutex<dyn FlipperProtocol>> =
        Arc::new(Mutex::new(MockFlipper(count.clone())));
    (
        McpServer::new(protocol, Arc::new(LogBuffer::new()), policy).unwrap(),
        count,
    )
}
/// Send a request with the metadata that MCP requires, so that only its own content can fail.
fn response(server: &McpServer, mut request: Value) -> Value {
    request["params"]["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    raw_response(server, request)
}
fn raw_response(server: &McpServer, request: Value) -> Value {
    let mut output = Vec::new();
    assert!(
        server
            .handle_request_streaming(&request.to_string(), &mut output)
            .unwrap()
    );
    serde_json::from_slice(&output).unwrap()
}
#[test]
fn version_and_source_catalog_are_consistent() {
    assert_eq!(flipper_mcp::VERSION, "1.0.0");
    let definitions: Vec<_> = builtin::register_all()
        .iter()
        .flat_map(|m| m.tools())
        .collect();
    assert_eq!(definitions.len(), 34);
    for tool in definitions {
        assert!(!tool.name.starts_with("c2_"));
        assert_ne!(tool.name, "system_ps");
    }
}
#[test]
fn credentials_fail_closed() {
    let token = "a".repeat(64);
    assert!(security::validate_token(&token).is_ok());
    assert!(!security::authorized(None, &token));
    assert!(!security::authorized(Some("Bearer "), ""));
    assert!(security::authorized(
        Some(&format!("Bearer {token}")),
        &token
    ));
    assert!(!security::authorized(
        Some(&format!("Bearer {}", "b".repeat(64))),
        &token
    ));
    assert!(!security::allowed_origin(Some("null")));
}
#[test]
fn redirects_count_as_failed_connections() {
    for redirect in [300, 301, 302, 303, 307, 308, 399] {
        assert!(security::refuse_redirect(redirect) < 0);
    }
    // Connected and the errors of the transport stay what they are.
    for other in [0, -1, 1, 101, 200, 401, 503] {
        assert_eq!(security::refuse_redirect(other), other);
    }
}
#[test]
fn readonly_default_and_removed_tools_cannot_execute() {
    let (server, count) = fixture(ToolPolicy::default());
    server.set_enabled(true);
    assert_eq!(server.list_tool_names().len(), 9);
    for name in [
        "system_power_off",
        "execute_command",
        "register_c_tool",
        "subghz_tx_from_file",
        "change_temperature",
    ] {
        let reply = response(
            &server,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":{}}}),
        );
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
}
#[test]
fn bad_arguments_are_tool_errors_and_never_reach_the_device() {
    let (server, count) = fixture(ToolPolicy::default());
    server.set_enabled(true);
    let call = |params: Value| {
        response(
            &server,
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":params}),
        )
    };
    for arguments in [
        json!({}),
        json!({"pin":"PA9"}),
        json!({"pin":7}),
        json!({"pin":"PA7","x":1}),
    ] {
        let reply = call(json!({"name":"gpio_read","arguments":arguments}));
        assert_eq!(reply["result"]["isError"], true, "{reply}");
        assert!(reply["result"]["content"][0]["text"].is_string());
    }
    // Malformed calls and disabled tools stay protocol errors, whatever their arguments.
    for params in [
        json!({"name":"gpio_read","arguments":[]}),
        json!({"name":"gpio_read","arguments":null}),
        json!({"name":"gpio_set","arguments":{"pin":"PA7","value":2}}),
        json!({"name":"marauder_protocol_info","arguments":{}}),
        json!({"arguments":{}}),
    ] {
        let reply = call(params);
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
}
#[test]
fn relay_backoff_grows_and_resets_only_after_a_working_session() {
    let mut backoff = Backoff::default();
    let mut delay = |session| backoff.after(Duration::from_secs(session)).as_secs();
    // A connection attempt may fail only after its 60 second deadline.
    let failed: Vec<_> = [0, 61, 10, 70, 0, 61, 0].map(&mut delay).into();
    assert_eq!(failed, [2, 4, 8, 16, 32, 60, 60]);
    assert_eq!(delay(3600), 2);
    assert_eq!(delay(0), 4);
}
#[test]
fn local_stop_denies_all_transports() {
    let (server, count) = fixture(ToolPolicy::default());
    let request = json!({"jsonrpc":"2.0","id":"x","method":"tools/call","params":{"name":"system_device_info"}});
    let stopped = |reply: Value| assert_eq!(reply["error"]["code"], -31000, "{reply}");
    stopped(response(&server, request.clone()));
    server.set_enabled(true);
    assert_eq!(
        response(&server, request.clone())["result"]["isError"],
        false
    );
    server.set_enabled(false);
    stopped(response(&server, request));
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
#[test]
fn notifications_have_no_effects_or_response() {
    let (server, count) = fixture(ToolPolicy::from_csv("system_power_off").unwrap());
    server.set_enabled(true);
    let mut output = Vec::new();
    assert!(
        !server
            .handle_request_streaming(
                r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"system_power_off"}}"#,
                &mut output
            )
            .unwrap()
    );
    assert!(output.is_empty());
    assert_eq!(count.load(Ordering::SeqCst), 0);
}
#[test]
fn discovery_is_truthful_and_does_not_advertise_empty_capabilities() {
    let (server, _) = fixture(ToolPolicy::default());
    server.set_enabled(true);
    let reply = response(
        &server,
        json!({"jsonrpc":"2.0","id":1,"method":"server/discover"}),
    );
    let result = &reply["result"];
    assert_eq!(result["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(result["capabilities"], json!({"tools":{}}));
}
#[test]
fn every_result_is_complete_and_names_the_server() {
    let (server, _) = fixture(ToolPolicy::default());
    server.set_enabled(true);
    let call = |method: &str, params: Value| {
        response(
            &server,
            json!({"jsonrpc":"2.0","id":"a","method":method,"params":params}),
        )
    };
    for (reply, cacheable) in [
        (call("server/discover", json!({})), true),
        (call("tools/list", json!({})), true),
        (call("tools/call", json!({"name":"system_uptime"})), false),
        (call("tools/call", json!({"name":"gpio_read"})), false),
    ] {
        assert_eq!(reply["id"], "a");
        let result = &reply["result"];
        assert_eq!(result["resultType"], "complete", "{reply}");
        assert_eq!(
            result["_meta"]["io.modelcontextprotocol/serverInfo"],
            json!({"name":"flipper-mcp","version":"1.0.0"})
        );
        assert_eq!(result["ttlMs"].is_u64(), cacheable, "{reply}");
        // The list depends on this board's allowlist: a shared cache must not pass it on.
        assert_eq!(result["cacheScope"] == "private", cacheable, "{reply}");
    }
    let listed = call("tools/list", json!({}));
    assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 9);
    let paged = call("tools/list", json!({"cursor":"x"}));
    assert_eq!(paged["error"]["code"], -32602);
}
#[test]
fn requests_without_valid_metadata_never_reach_the_device() {
    let (server, count) = fixture(ToolPolicy::default());
    server.set_enabled(true);
    let version = "io.modelcontextprotocol/protocolVersion";
    let capabilities = "io.modelcontextprotocol/clientCapabilities";
    for (method, meta, code) in [
        ("tools/call", json!(null), -32602),
        ("tools/call", json!({}), -32602),
        ("tools/call", json!({capabilities:{}}), -32602),
        ("tools/call", json!({version:"2026-07-28"}), -32602),
        (
            "tools/call",
            json!({version:"2026-07-28",capabilities:[]}),
            -32602,
        ),
        (
            "tools/call",
            json!({version:"2025-11-25",capabilities:{}}),
            -32022,
        ),
        (
            "ping",
            json!({version:"2026-07-28",capabilities:{}}),
            -32601,
        ),
        (
            "initialize",
            json!({version:"2026-07-28",capabilities:{}}),
            -32601,
        ),
    ] {
        let reply = raw_response(
            &server,
            json!({"jsonrpc":"2.0","id":5,"method":method,"params":{"name":"system_uptime","_meta":meta}}),
        );
        assert_eq!(reply["error"]["code"], code, "{reply}");
        assert_eq!(reply["id"], 5);
        // An older client can show nothing but this message.
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains("2026-07-28"), "{message}");
        let unsupported = json!({"supported":["2026-07-28"],"requested":"2025-11-25"});
        assert_eq!(reply["error"]["data"] == unsupported, code == -32022);
    }
    assert_eq!(count.load(Ordering::SeqCst), 0);
}
#[test]
fn http_headers_must_match_the_body() {
    let body = |method: &str, name: &str, version: &str| {
        let text = json!({"jsonrpc":"2.0","id":1,"method":method,"params":{"name":name,"_meta":{
            "io.modelcontextprotocol/protocolVersion":version,
            "io.modelcontextprotocol/clientCapabilities":{}}}});
        parse_request(&text.to_string()).unwrap()
    };
    let call = body("tools/call", "gpio_read", "2026-07-28");
    let check = |request, version: &str, method: &str, name: &str| {
        let headers = [
            ("mcp-protocol-version", version),
            ("mcp-method", method),
            ("mcp-name", name),
        ];
        let headers = Headers::read(|wanted| {
            let found = headers.iter().find(|(n, _)| wanted.eq_ignore_ascii_case(n));
            found.map(|(_, value)| *value).filter(|v| !v.is_empty())
        });
        check_http(request, &headers)
            .err()
            .map(|e| (e.code, e.http_status()))
    };
    let mismatch = Some((-32020, 400));
    let now = "2026-07-28";
    assert_eq!(check(&call, now, "tools/call", "gpio_read"), None);
    let encoded = "=?base64?Z3Bpb19yZWFk?=";
    assert_eq!(check(&call, now, "tools/call", encoded), None);
    for (version, method, name) in [
        ("", "tools/call", "gpio_read"),
        (now, "", "gpio_read"),
        (now, "tools/call", ""),
        ("2025-11-25", "tools/call", "gpio_read"),
        (now, "tools/list", "gpio_read"),
        (now, "Tools/Call", "gpio_read"),
        (now, "tools/call", "system_uptime"),
        (now, "tools/call", "=?base64?c3lzdGVtX3VwdGltZQ==?="),
        (now, "tools/call", "=?base64?Z3Bpb19yZWF?="),
    ] {
        let outcome = check(&call, version, method, name);
        assert_eq!(outcome, mismatch, "{version:?} {method:?} {name:?}");
    }
    let old = body("tools/list", "", "2025-11-25");
    assert_eq!(check(&old, "2025-11-25", "", ""), Some((-32022, 400)));
    let removed = body("ping", "", now);
    assert_eq!(check(&removed, now, "ping", ""), Some((-32601, 404)));
    // What a 2025-11-25 client sends first: no header and the version outside `_meta`.
    let legacy = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"old","version":"1"}}}"#;
    let legacy = parse_request(legacy).unwrap();
    assert_eq!(check(&legacy, "", "", ""), mismatch);
}
#[test]
fn invalid_rpc_shapes_are_rejected() {
    for body in [
        r#"[]"#,
        r#"{}"#,
        r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":1.5,"method":"ping"}"#,
        r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","id":true,"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","method":"ping","params":[]}"#,
    ] {
        assert!(parse_request(body).is_err(), "{body}");
    }
    // An error repeats the request's ID if that can be read, and has none otherwise.
    let error = |body| parse_request(body).unwrap_err().to_json();
    let shape = error(r#"{"jsonrpc":"2.0","id":7,"method":"tools/list","params":[]}"#);
    assert_eq!(shape["id"], 7);
    for body in ["{", r#"{"jsonrpc":"2.0","id":null,"method":"x"}"#] {
        assert!(error(body).get("id").is_none());
    }
    let numeric = parse_request(r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#).unwrap();
    let text = parse_request(r#"{"jsonrpc":"2.0","id":"7","method":"ping"}"#).unwrap();
    assert_ne!(numeric.id, text.id);
    assert!(
        parse_request(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .unwrap()
            .id
            .is_none()
    );
}
/// Counts writes as the board's HTTP server does: each one becomes a chunk with its own sends.
#[derive(Default)]
struct Chunks(Vec<usize>);
impl std::io::Write for Chunks {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.push(bytes.len());
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[test]
fn answers_leave_in_few_chunks() {
    let (server, _) = fixture(ToolPolicy::default());
    server.set_enabled(true);
    let list = json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"_meta":{
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    }}});
    for body in [list.to_string(), "{".into()] {
        let (mut chunks, mut whole) = (Chunks::default(), Vec::new());
        server.handle_request_streaming(&body, &mut chunks).unwrap();
        server.handle_request_streaming(&body, &mut whole).unwrap();
        assert_eq!(chunks.0.iter().sum::<usize>(), whole.len());
        assert!(chunks.0.len() <= 1 + whole.len() / 512, "{:?}", chunks.0);
    }
}
#[test]
fn deep_nesting_is_refused_before_the_parser_recurses() {
    let request = |open: &str, close: &str, depth: usize| {
        let (open, close) = (open.repeat(depth), close.repeat(depth));
        format!(r#"{{"jsonrpc":"2.0","id":1,"method":"x","params":{{"a":{open}1{close}}}}}"#)
    };
    // The request and its parameters are the first two levels.
    for (open, close) in [("[", "]"), (r#"{"a":"#, "}")] {
        assert!(parse_request(&request(open, close, 10)).is_ok());
        for depth in [11, 100, 2000] {
            let error = parse_request(&request(open, close, depth)).unwrap_err();
            assert_eq!(error.code, -32700);
            assert!(error.message.contains("nested"), "{}", error.message);
        }
    }
    // Brackets in texts are no nesting, also behind escaped quotes and backslashes.
    let text = format!(r#""\"{}\\""#, "[{".repeat(50));
    let request = request("", "", 0).replace(":1}", &format!(":{text}}}"));
    assert!(parse_request(&request).is_ok(), "{request}");
}
#[test]
fn validation_rejects_injection_and_wrong_types_before_uart() {
    let definitions: Vec<_> = builtin::register_all()
        .iter()
        .flat_map(|m| m.tools())
        .collect();
    let validate = |name: &str, args: Value| {
        let mut tool = definitions.iter().find(|t| t.name == name).unwrap().clone();
        security::harden_definition(&mut tool);
        security::validate_arguments(&tool, &args)
    };
    assert!(validate("gpio_set", json!({"pin":"PA7","value":1})).is_ok());
    assert!(validate("gpio_set", json!({"pin":"PA7","value":"1"})).is_err());
    assert!(validate("gpio_set", json!({"pin":"PA7","value":2})).is_err());
    assert!(validate("gpio_read", json!({"pin":"PA7|power off"})).is_err());
    assert!(validate("gpio_read", json!({"pin":"PA7","extra":true})).is_err());
    assert!(validate("ir_tx_raw", json!({"timings":"9000 4500 560 560"})).is_ok());
    assert!(validate("ir_tx_raw", json!({"timings":"9000 -1"})).is_err());
    assert!(validate("subghz_rx", json!({"frequency":350000000})).is_err());
    assert!(validate("ble_hid_type", json!({"text":"x".repeat(200),"delay":500})).is_err());
    assert!(validate("ble_hid_start", json!({"name":"too-long-name"})).is_err());
}
#[test]
fn paths_cannot_read_credentials_or_escape_sandbox() {
    assert!(security::validate_path(security::FILE_ROOT, true).is_ok());
    for suffix in ["/../config.txt", "//file", "/./file", "/x/", "/with space"] {
        assert!(
            security::validate_path(&format!("{}{suffix}", security::FILE_ROOT), false).is_err()
        );
    }
    assert!(security::validate_path("/ext/apps_data/flipper_mcp/config.txt", false).is_err());
}
#[test]
fn settings_update_is_atomic_and_keeps_significant_spaces() {
    let mut settings = Settings::default();
    let token = "a".repeat(64);
    settings
        .merge_from_pipe_pairs(&format!(
            "ssid=%20network%20|password=%20password%20|token={token}"
        ))
        .unwrap();
    assert_eq!(settings.wifi_ssid, " network ");
    assert_eq!(settings.wifi_password, " password ");
    assert!(settings.ready());
    assert!(
        settings
            .merge_from_pipe_pairs("ssid=replaced|device=INVALID")
            .is_err()
    );
    assert_eq!(settings.wifi_ssid, " network ");
    assert!(settings.merge_from_pipe_pairs("ssid=a|ssid=b").is_err());
    assert!(
        settings
            .merge_from_pipe_pairs("allowed_tools=execute_command")
            .is_err()
    );
}
#[test]
fn allowlist_is_exact_and_has_no_wildcards_or_empty_members() {
    assert!(ToolPolicy::from_csv("").is_ok());
    for value in [
        "*",
        "gpio_set,",
        "gpio_set,,gpio_read",
        "gpio_set,gpio_set",
        " gpio_set",
    ] {
        assert!(ToolPolicy::from_csv(value).is_err());
    }
}
#[test]
fn uart_codec_preserves_unicode_percent_pipes_and_literal_backslashes() {
    let value = "literal\\n|100%\n\r你好";
    assert_eq!(
        framing::decode_payload(&framing::encode_payload(value)).unwrap(),
        value
    );
    for value in ["%", "%A", "%GG", "%00", "\n"] {
        assert!(framing::decode_payload(value).is_err());
    }
    assert_eq!(
        framing::parse_reply("CLI_OK|9|done%0A", 9).unwrap(),
        Some((true, "done\n".into()))
    );
    assert!(framing::parse_reply("CLI_OK|8|stale", 9).unwrap().is_none());
}
#[test]
fn line_decoder_preserves_partial_lines_and_discards_overflow_whole() {
    let mut decoder = LineDecoder::default();
    assert!(decoder.push(b'a').is_none());
    assert!(decoder.push(b'b').is_none());
    assert_eq!(decoder.push(b'\n').unwrap().unwrap(), "ab");
    for _ in 0..MAX_LINE_BYTES + 10 {
        decoder.push(b'x');
    }
    assert!(decoder.push(b'\n').unwrap().is_err());
    decoder.push(b'y');
    assert_eq!(decoder.push(b'\n').unwrap().unwrap(), "y");
}
#[test]
fn log_buffer_is_unicode_safe_and_bounded() {
    let log = LogBuffer::new();
    for _ in 0..30 {
        log.push(&"好".repeat(100));
    }
    assert_eq!(log.snapshot().len(), 20);
}
/// An operation that lasts until the test ends it.
struct SlowFlipper {
    calls: Arc<AtomicUsize>,
    started: mpsc::Sender<()>,
    finish: Mutex<mpsc::Receiver<()>>,
}
impl FlipperProtocol for SlowFlipper {
    fn execute_command(&mut self, _: &str) -> Result<String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.started.send(())?;
        self.finish.get_mut().unwrap().recv()?;
        Ok("done".into())
    }
    fn write_file(&mut self, _: &str, _: &str) -> Result<()> {
        unreachable!("no test writes a file")
    }
}
#[test]
fn a_second_operation_is_refused_and_never_queued() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (started, has_started) = mpsc::channel();
    let (end, finish) = mpsc::channel();
    let protocol = Arc::new(Mutex::new(SlowFlipper {
        calls: calls.clone(),
        started,
        finish: Mutex::new(finish),
    }));
    let registry = ModuleRegistry::new(protocol, ToolPolicy::default()).unwrap();
    let call = || registry.call_tool("system_device_info", &json!({}));
    thread::scope(|scope| {
        let first = scope.spawn(call);
        has_started.recv().unwrap();
        let second = call();
        assert!(second.is_error && second.content[0].text.starts_with("DEVICE_BUSY"));
        end.send(()).unwrap();
        assert!(!first.join().unwrap().is_error);
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
#[test]
fn status_traffic_of_the_board_does_not_look_like_an_operation() {
    let calls = Arc::new(AtomicUsize::new(0));
    let protocol: Arc<Mutex<dyn FlipperProtocol>> =
        Arc::new(Mutex::new(MockFlipper(calls.clone())));
    let registry = ModuleRegistry::new(protocol.clone(), ToolPolicy::default()).unwrap();
    // The main loop holds the adapter for moments: to read the companion's commands, every 250 ms,
    // and to send status and logs.
    let status = protocol.lock().unwrap();
    let result = thread::scope(|scope| {
        let call = scope.spawn(|| registry.call_tool("system_device_info", &json!({})));
        thread::sleep(Duration::from_millis(50));
        drop(status);
        call.join().unwrap()
    });
    assert!(!result.is_error, "{}", result.content[0].text);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
struct MockLines {
    lines: VecDeque<String>,
    sent: Arc<Mutex<Vec<Vec<u8>>>>,
}
impl LineIo for MockLines {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.sent.lock().unwrap().push(bytes.to_vec());
        Ok(())
    }
    fn read_line(&mut self, _: u32) -> Result<Option<String>> {
        Ok(self.lines.pop_front())
    }
}
#[test]
fn marauder_only_sends_a_correlated_protocol_probe() {
    let line = r#"> @MARAUDER:{"protocol":1,"tx":"fmcp-1","command":"protocolinfo","status":"success","code":"OK","firmware":"test","capabilities":[]}"#;
    let sent = Arc::new(Mutex::new(Vec::new()));
    let io = MockLines {
        lines: VecDeque::from(["boot text".into(), line.into()]),
        sent: sent.clone(),
    };
    let mut adapter = MarauderAdapter::new(io);
    assert_eq!(adapter.protocol_info().unwrap()["firmware"], "test");
    assert_eq!(sent.lock().unwrap()[0], b"protocolinfo --machine fmcp-1\n");
    assert!(parse_protocol_info(line, "different").unwrap().is_none());
    // Attached through the server: arguments are refused before anything reaches the adapter.
    let io = MockLines {
        lines: VecDeque::from([line.to_string()]),
        sent: sent.clone(),
    };
    let (mut server, _) = fixture(ToolPolicy::default());
    server
        .attach_marauder(Box::new(MarauderAdapter::new(io)))
        .unwrap();
    server.set_enabled(true);
    let probes = sent.lock().unwrap().len();
    let reply = response(
        &server,
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"marauder_protocol_info","arguments":{"x":1}}}),
    );
    assert_eq!(reply["result"]["isError"], true);
    assert_eq!(sent.lock().unwrap().len(), probes);
    assert!(
        parse_protocol_info("@MARAUDER:{}", "fmcp-1")
            .unwrap()
            .is_none()
    );
}

#[test]
fn uart_rejects_nul_frames_and_noncanonical_ids() {
    let mut decoder = LineDecoder::default();
    for byte in b"CLI_OK|1|ok\0ignored" {
        assert!(decoder.push(*byte).is_none());
    }
    assert!(decoder.push(b'\n').unwrap().is_err());
    for invalid in ["CLI_OK|+1|ok", "CLI_OK|0|ok", "CLI_OK|4294967296|ok"] {
        assert!(framing::parse_reply(invalid, 1).is_err());
    }
}
