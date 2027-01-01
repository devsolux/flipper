//! Native ESP32-S2 entry point. The local companion app owns provisioning and stop/start.
use anyhow::Result;
use esp_idf_svc::{
    eventloop::EspSystemEventLoop, hal::peripherals::Peripherals, log::EspLogger,
    nvs::EspDefaultNvsPartition,
};
use flipper_mcp::{
    config::{NvsConfig, Settings},
    log_buffer::LogBuffer,
    mcp::{McpServer, transport::HttpServerManager},
    security::ToolPolicy,
    tunnel,
    uart::{FapMessage, FapProtocol, FlipperProtocol, UartTransport},
    wifi,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

fn save_configuration(store: &mut NvsConfig, settings: &mut Settings, payload: &str) -> Result<()> {
    let mut candidate = settings.clone();
    candidate.merge_from_pipe_pairs(payload)?;
    anyhow::ensure!(candidate.ready(), "SSID and a valid API token are required");
    store.save_settings(&candidate)?;
    *settings = candidate;
    Ok(())
}
fn reboot() -> ! {
    thread::sleep(Duration::from_millis(150));
    // ESP-IDF performs a whole-chip restart; all in-flight work is abandoned.
    unsafe { esp_idf_svc::sys::esp_restart() }
}
fn main() -> Result<()> {
    esp_idf_svc::sys::link_patches();
    EspLogger::initialize_default();
    log::info!("Flipper MCP {}", env!("CARGO_PKG_VERSION"));
    let peripherals = Peripherals::take()?;
    let event_loop = EspSystemEventLoop::take()?;
    let partition = EspDefaultNvsPartition::take()?;
    let mut store = NvsConfig::new(partition.clone())?;
    let mut settings = Settings::default();
    if store.load_settings(&mut settings).is_err() {
        log::warn!("Stored configuration rejected; local provisioning is required");
        settings = Settings::default();
    }
    let mut uart = UartTransport::new(
        peripherals.uart0,
        peripherals.pins.gpio43,
        peripherals.pins.gpio44,
        settings.uart_baud_rate,
    )?;
    // Never transmit while the Flipper expansion protocol owns the UART.
    loop {
        if let Ok(Some(line)) = uart.read_line(1000)
            && line == "PING|1.0.0"
        {
            break;
        }
    }
    let fap = Arc::new(Mutex::new(FapProtocol::new(uart)));
    fap.lock().unwrap().push_pong();
    while !settings.ready() {
        fap.lock().unwrap().push_status("status=needs_config");
        // Release the mutex before dispatch; handlers may take it again.
        let messages = fap.lock().unwrap().poll_messages();
        for message in messages {
            match message {
                FapMessage::Config(payload) => {
                    let result = if save_configuration(&mut store, &mut settings, &payload).is_ok()
                    {
                        "ok"
                    } else {
                        "err:invalid_config_or_storage"
                    };
                    fap.lock().unwrap().push_ack("config", result);
                }
                FapMessage::Ping => fap.lock().unwrap().push_pong(),
                FapMessage::Cmd(command) => {
                    if command == "reboot" {
                        fap.lock().unwrap().push_ack("reboot", "ok");
                        reboot();
                    }
                    fap.lock().unwrap().push_ack(&command, "err:needs_config");
                }
            }
        }
        thread::sleep(Duration::from_millis(250));
    }
    let mut wifi = wifi::create_wifi(peripherals.modem, event_loop, partition, &settings)?;
    while wifi::start_and_connect(&mut wifi).is_err() {
        fap.lock().unwrap().push_status("status=wifi_error");
        for _ in 0..20 {
            let messages = fap.lock().unwrap().poll_messages();
            for message in messages {
                match message {
                    FapMessage::Ping => fap.lock().unwrap().push_pong(),
                    FapMessage::Config(payload) => {
                        if save_configuration(&mut store, &mut settings, &payload).is_ok() {
                            fap.lock().unwrap().push_ack("config", "ok");
                            // Apply all settings together; never mix old credentials/new policy.
                            reboot();
                        }
                        fap.lock()
                            .unwrap()
                            .push_ack("config", "err:invalid_config_or_storage");
                    }
                    FapMessage::Cmd(command) => {
                        if command == "reboot" {
                            fap.lock().unwrap().push_ack("reboot", "ok");
                            reboot();
                        }
                        fap.lock()
                            .unwrap()
                            .push_ack(&command, "err:wifi_not_connected");
                    }
                }
            }
            thread::sleep(Duration::from_millis(250));
        }
    }
    let logs = Arc::new(LogBuffer::new());
    let protocol: Arc<Mutex<dyn FlipperProtocol>> = fap.clone();
    let policy = ToolPolicy::from_csv(&settings.allowed_tools)?;
    #[allow(unused_mut)]
    let mut server = McpServer::new(protocol, logs.clone(), policy)?;
    #[cfg(feature = "marauder")]
    {
        // A SECOND ESP32 running Marauder is required. These pins are not UART0.
        let uart = UartTransport::new(
            peripherals.uart1,
            peripherals.pins.gpio1,
            peripherals.pins.gpio2,
            115200,
        )?;
        let adapter = flipper_mcp::marauder::MarauderAdapter::new(uart);
        if server.attach_marauder(Box::new(adapter)).is_err() {
            logs.push("Marauder probe failed; optional tool is not advertised");
        }
    }
    let server = Arc::new(server);
    let mut http = HttpServerManager::new(server.clone(), settings.api_token.clone());
    http.start()?;
    let _mdns = tunnel::start_mdns_if_available(&settings.device_name);
    // Keep SNTP alive for certificate validity checks on the outbound WSS channel.
    let _sntp = if settings.relay_url.is_empty() {
        None
    } else {
        Some(esp_idf_svc::sntp::EspSntp::new_default()?)
    };
    let relay_connected = Arc::new(AtomicBool::new(false));
    tunnel::start_tunnel_if_available(
        &settings.relay_url,
        &settings.api_token,
        &settings.device_name,
        server.clone(),
        relay_connected.clone(),
    );
    logs.push("Authenticated MCP started; permissions loaded from local configuration");
    fap.lock().unwrap().push_tools(&server.list_tool_names());
    let mut requires_reboot = false;
    let mut wifi_up = true;
    let mut ticks = 0u32;
    loop {
        thread::sleep(Duration::from_millis(250));
        let messages = fap.lock().unwrap().poll_messages();
        for message in messages {
            match message {
                FapMessage::Ping => fap.lock().unwrap().push_pong(),
                FapMessage::Config(payload) => {
                    let result = if save_configuration(&mut store, &mut settings, &payload).is_ok()
                    {
                        http.stop(); // Also gates requests arriving through the relay.
                        requires_reboot = true;
                        logs.push("Configuration saved. Server disabled until board reboot");
                        "ok"
                    } else {
                        "err:invalid_config_or_storage"
                    };
                    fap.lock().unwrap().push_ack("config", result);
                }
                FapMessage::Cmd(command) => {
                    let result = match command.as_str() {
                        "stop" => {
                            http.stop();
                            "ok"
                        }
                        "start" | "restart" if requires_reboot => "err:reboot_required",
                        "start" => {
                            if http.start().is_ok() {
                                "ok"
                            } else {
                                "err:http_start"
                            }
                        }
                        "restart" => {
                            if http.restart().is_ok() {
                                "ok"
                            } else {
                                "err:http_start"
                            }
                        }
                        "refresh_tools" => {
                            fap.lock().unwrap().push_tools(&server.list_tool_names());
                            "ok"
                        }
                        "status" => "ok",
                        "reboot" => {
                            fap.lock().unwrap().push_ack("reboot", "ok");
                            reboot();
                        }
                        _ => "err:unknown_command",
                    };
                    fap.lock().unwrap().push_ack(&command, result);
                }
            }
        }
        ticks = ticks.wrapping_add(1);
        // The driver does not reconnect by itself after losing the access point. This only
        // starts an attempt; the next check sees the result.
        if ticks.is_multiple_of(60) {
            let up = wifi.is_connected().unwrap_or(false);
            if !up {
                let _ = wifi.wifi_mut().connect();
            }
            if up != wifi_up {
                wifi_up = up;
                logs.push(if up {
                    "WiFi reconnected"
                } else {
                    "WiFi connection lost; reconnecting"
                });
            }
        }
        if ticks.is_multiple_of(20) {
            let ip = wifi
                .wifi()
                .sta_netif()
                .get_ip_info()
                .map(|info| info.ip.to_string())
                .unwrap_or_else(|_| "unavailable".into());
            let state = if requires_reboot {
                "reboot_required"
            } else if http.is_running() {
                "running"
            } else {
                "stopped"
            };
            let relay = if relay_connected.load(Ordering::Acquire) {
                "connected"
            } else {
                "disconnected"
            };
            let peer = fap.lock().unwrap();
            peer.push_status(&format!(
                "ip={ip}|server={state}|device={}|ver={}|relay={relay}",
                settings.device_name,
                env!("CARGO_PKG_VERSION")
            ));
            for line in logs.snapshot() {
                peer.push_log(&line);
            }
        }
    }
}
