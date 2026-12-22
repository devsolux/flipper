use anyhow::Result;
use flipper_mcp::{
    config::Settings,
    log_buffer::LogBuffer,
    marauder::{LineIo, MarauderAdapter, MarauderDevice, parse_protocol_info},
    mcp::{McpServer, jsonrpc::parse_request},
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
    },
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
fn response(server: &McpServer, request: Value) -> Value {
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
    assert_eq!(flipper_mcp::VERSION, "1.0.1");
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
        assert!(reply.get("error").is_some());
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
    assert!(response(&server, request.clone()).get("error").is_some());
    server.set_enabled(true);
    assert_eq!(
        response(&server, request.clone())["result"]["isError"],
        false
    );
    server.set_enabled(false);
    assert!(response(&server, request).get("error").is_some());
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
fn initialize_is_truthful_and_does_not_advertise_empty_capabilities() {
    let (server, _) = fixture(ToolPolicy::default());
    server.set_enabled(true);
    let reply = response(
        &server,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
    );
    assert_eq!(reply["result"]["serverInfo"]["version"], "1.0.1");
    assert!(reply["result"]["capabilities"].get("resources").is_none());
    assert_eq!(reply["result"]["serverInfo"]["name"], "flipper-mcp");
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
#[test]
fn busy_adapter_is_not_queued() {
    let count = Arc::new(AtomicUsize::new(0));
    let protocol: Arc<Mutex<dyn FlipperProtocol>> =
        Arc::new(Mutex::new(MockFlipper(count.clone())));
    let registry = ModuleRegistry::new(protocol.clone(), ToolPolicy::default()).unwrap();
    let _lock = protocol.lock().unwrap();
    assert!(
        registry
            .call_tool("system_device_info", &json!({}))
            .is_error
    );
    assert_eq!(count.load(Ordering::SeqCst), 0);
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
