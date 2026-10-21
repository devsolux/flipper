# Complete tool coverage — 1.0.0

This is an inventory and implementation-status matrix, **not a claim of complete hardware support**. Every entry has `hardware_verified=false`. Runtime tools are the fixed source registry filtered by local policy, plus an optional successful Marauder protocol probe.

## Counts

| Inventory | Retained / implemented in source | Removed | Not implemented |
|---|---:|---:|---:|
| 47 original Flipper definitions | 34 | 12 | 1 |
| 62 Marauder CLI commands | 1 optional diagnostic adapter | 0 | 61 |

Nine retained Flipper tools are default-enabled; 25 require explicit local opt-in. The optional Marauder diagnostic requires a separate MCU, a feature build and a successful probe. No unsafe/unimplemented entry is secretly enabled through a generic command tool.

## Flipper: all 47 original definitions

| Source tool | Module | 1.0.0 status | Default | Notes |
|---|---|---|---|---|
| `ble_beacon` | ble | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ble_beacon_stop` | ble | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ble_hid_mouse` | ble | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ble_hid_press` | ble | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ble_hid_start` | ble | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ble_hid_stop` | ble | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ble_hid_type` | ble | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ble_info` | ble | Source implementation retained | Read-only enabled | Native SDK behavior still requires build and hardware validation. |
| `c2_configure` | c2 | Removed | Unavailable | RF command-and-control surface removed. |
| `c2_ping` | c2 | Removed | Unavailable | RF command-and-control surface removed. |
| `c2_recv` | c2 | Removed | Unavailable | RF command-and-control surface removed. |
| `c2_send` | c2 | Removed | Unavailable | RF command-and-control surface removed. |
| `c2_status` | c2 | Removed | Unavailable | RF command-and-control surface removed. |
| `change_temperature` | building_mgmt | Removed | Unavailable | Misleading building-management wrapper over RF C2 removed. |
| `check_air_quality` | building_mgmt | Removed | Unavailable | Misleading building-management wrapper over RF C2 removed. |
| `execute_command` | administration | Removed | Unavailable | Unrestricted remote command passthrough removed. |
| `gpio_mode` | gpio | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `gpio_read` | gpio | Source implementation retained | Read-only enabled | Native SDK behavior still requires build and hardware validation. |
| `gpio_set` | gpio | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `hvac_zone_status` | building_mgmt | Removed | Unavailable | Misleading building-management wrapper over RF C2 removed. |
| `ibutton_emulate` | ibutton | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ibutton_read` | ibutton | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ibutton_read_and_save` | ibutton | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ir_tx` | infrared | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `ir_tx_raw` | infrared | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `nfc_detect` | nfc | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `nfc_emulate` | nfc | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `read_occupancy_sensor` | building_mgmt | Removed | Unavailable | Misleading building-management wrapper over RF C2 removed. |
| `register_c_tool` | administration | Removed | Unavailable | Pseudo-C/dynamic executable registration removed. |
| `rfid_emulate` | rfid | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `rfid_read` | rfid | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `rfid_read_and_save` | rfid | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `storage_list` | storage | Source implementation retained | Read-only enabled | Native SDK behavior still requires build and hardware validation. |
| `storage_read` | storage | Source implementation retained | Read-only enabled | Native SDK behavior still requires build and hardware validation. |
| `storage_remove` | storage | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `storage_stat` | storage | Source implementation retained | Read-only enabled | Native SDK behavior still requires build and hardware validation. |
| `storage_write` | storage | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `subghz_rx` | subghz | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `subghz_tx` | subghz | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `subghz_tx_from_file` | subghz | Unimplemented; not advertised | Unavailable | Original file worker did not start asynchronous radio TX; do not advertise false success. |
| `system_device_info` | system | Source implementation retained | Read-only enabled | Native SDK behavior still requires build and hardware validation. |
| `system_free` | system | Source implementation retained | Read-only enabled | Native SDK behavior still requires build and hardware validation. |
| `system_power_info` | system | Source implementation retained | Read-only enabled | Native SDK behavior still requires build and hardware validation. |
| `system_power_off` | system | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `system_power_reboot` | system | Source implementation retained | Opt-in only | Native SDK behavior still requires build and hardware validation. |
| `system_ps` | system | Removed | Unavailable | Native handler returned memory data, not a process listing. |
| `system_uptime` | system | Source implementation retained | Read-only enabled | Native SDK behavior still requires build and hardware validation. |

## Marauder: all 62 inventoried CLI commands

The descriptions and caveats below come from the supplied prior inventory and upstream CLI review. They document the scope to assess, **not an implementation promise or an invocation guide**. RF disruption, credential interception, impersonation and HID-related features must not be automatically exposed merely to reach a command-count target.

| CLI command | MCP status | Capability in upstream inventory | Caveats / hardware gates |
|---|---|---|---|
| `help` | **Not implemented** | Built-in CLI help | Read first; version-/board-specific capability probe |
| `info` | **Not implemented** | Device/build information; AP-index info | Read-only; use for firmware identity |
| `reboot` | **Not implemented** | Restart Marauder MCU | State-changing; requires confirmation |
| `update` | **Not implemented** | Firmware update from supported source | High-risk firmware modification; administrative only |
| `settings` | **Not implemented** | View/change/reset settings | Persistent configuration; restrict writes |
| `channel` | **Not implemented** | Query/set WiFi channel (`-s`) | Radio scheduler owns channel state |
| `clearlist` | **Not implemented** | Clear AP/station/SSID lists (`-a/-c/-s`) | State-changing local cache |
| `ls` | **Not implemented** | List files/directory | Requires applicable storage mount |
| `protocolinfo` | `marauder_protocol_info`: optional source adapter, unverified hardware | Machine/protocol information; `--machine <tx>` | Structured integration handshake where supported |
| `backupspiffs` | **Not implemented** | Backup SPIFFS to SD; optional machine ID | **COMPILE-GATED / storage hardware**; migration/backup job |
| `backupstatus` | **Not implemented** | Inspect saved SPIFFS backup; machine ID | **COMPILE-GATED** |
| `restorespiffs` | **Not implemented** | Restore SPIFFS from SD; machine ID | **HIGH RISK**; can reboot or overwrite data |
| `led` | **Not implemented** | Set LED color/rainbow | Board-dependent LED features |
| `brightness` | **Not implemented** | Cycle/set brightness | Screen/display-dependent |
| `stopscan` | **Not implemented** | Stop active scanning/attack/monitor (`-f` variant) | Essential idempotent cancellation primitive; verify effect per mode |
| `scanall` | **Not implemented** | Scan access points and stations | **Main current scan name**; read-only RF observation |
| `sniffraw` | **Not implemented** | Raw 802.11 frame capture/sniff | Privacy-sensitive capture; storage and retention limits |
| `sniffbeacon` | **Not implemented** | Beacon-frame monitoring | RF observation |
| `sniffprobe` | **Not implemented** | Probe request monitoring | Privacy-sensitive device identifiers |
| `sniffpwn` | **Not implemented** | Pwnagotchi-related observation | RF observation |
| `sniffpinescan` | **Not implemented** | WiFi Pineapple-related observation | RF observation |
| `sniffmultissid` | **Not implemented** | Multi-SSID observation | RF observation |
| `sniffdeauth` | **Not implemented** | Observe deauthentication frames | **Sniffer**, distinct from transmitting deauth |
| `sniffpmkid` | **Not implemented** | PMKID capture; options include active mode (`-d`) | Sensitive authentication data; **RISK-GATED**, especially active deauth option |
| `sniffsae` | **Not implemented** | Observe SAE authentication frames | Sensitive capture; ensure authorized test |
| `packetcount` | **Not implemented** | Packet counts / channel activity | Read-only monitor; jobs may run until stopped |
| `foxhunt` | **Not implemented** | RSSI-based target/device direction-finding for listed types | Can track identifiable devices; require consent |
| `mactrack` | **Not implemented** | MAC address tracking/monitoring | Privacy-sensitive; authorized scope only |
| `karma` | **Not implemented** | Probe-driven AP impersonation behavior | **HIGH RISK**; do not expose by default |
| `pingscan` | **Not implemented** | Local IP address sweep / discovery | Active network probing; allowlisted subnets |
| `arpscan` | **Not implemented** | ARP discovery | Active network probing; allowlisted subnets |
| `portscan` | **Not implemented** | Probe selected ports/services | Active network probing; allowlisted hosts/ports |
| `evilportal` | **Not implemented** | Evil portal / custom HTML AP functionality | **HIGH RISK**, potential credential interception; exclude from default tool set |
| `attack` | **Not implemented** | RF frame injection umbrella command | **HIGH RISK**, separately policy-gated mode and target authorization |
| `list` | **Not implemented** | Lists APs, stations, channels, probe SSIDs, BLE and other targets using `-s/-a/-c/-t/-i/-p/-b/-f/-x/-m` | Interpret each list type with runtime support; indexes are mutable |
| `select` | **Not implemented** | Select targets by AP/station/channel index or filter | Selected index is not a stable target identity |
| `ssid` | **Not implemented** | Add/generated/remove SSIDs (`-a/-r`) | Data configuration, often used by later test modes |
| `save` | **Not implemented** | Persist AP/SSID list (`-a/-s`) | Requires working storage |
| `load` | **Not implemented** | Restore AP/SSID list (`-a/-s`) | Requires working storage |
| `add` | **Not implemented** | Manually add AP or station record | Local list mutation; validate identifiers |
| `join` | **Not implemented** | Join selected/saved WiFi network with password | Credential handling and network state; do not log password |
| `randapmac` | **Not implemented** | Randomize AP MAC | State-changing identity operation |
| `randstamac` | **Not implemented** | Randomize station MAC | State-changing identity operation |
| `cloneapmac` | **Not implemented** | Clone selected AP MAC | Identity impersonation; **RISK-GATED** |
| `clonestamac` | **Not implemented** | Clone station MAC | Identity impersonation; **RISK-GATED** |
| `upload` | **Not implemented** | Upload wardrive records to configured service (`wdg/wigle/both`) | **COMPILE-GATED (`HAS_DIRECT_UPLOAD`)**, network/privacy sensitive; external side effect |
| `recon` | **Not implemented** | Coordinated `wifi`, `ble`, `status`, `stop` session | BLE requires BLE-capable board; job state is shared with scan subsystem |
| `wardrive` | **Not implemented** | WiFi geographic survey / logging | GPS+storage integration and fix; sensitive location trail |
| `wardrivepoi` | **Not implemented** | Tag location point of interest during wardrive | Needs active survey and valid GPS |
| `geofence` | **Not implemented** | List/set/clear geographic regions | Persistent state; geospatial validation required |
| `gpsdata` | **Not implemented** | GPS summary output | Valid only with functional GPS feed |
| `gps` | **Not implemented** | GPS fields/fix/satellites/coordinate details | Valid only with functional GPS feed |
| `nmea` | **Not implemented** | NMEA GPS stream/data | May be continuous; bound output |
| `gpspoi` | **Not implemented** | GPS point-of-interest operations | Requires GPS fix and storage where applicable |
| `gpstracker` | **Not implemented** | Start/stop GPS tracker (`-c`) | Long-running location collection; privacy controls |
| `remoteid` | **Not implemented** | `scan`, `list`, `track`, `clear` Remote ID records | Function present in current source; evolving/device-dependent support |
| `csimotion` | **Not implemented** | `start`, `recalibrate`, `status` CSI movement monitor | **COMPILE-GATED `HAS_CSI_MOTION`**; requires associated AP / compatible CSI feed |
| `sniffbt` | **Not implemented** | Scan `airtag`, `ibeacon`, `flipper`, `flock`, `meta` categories | **COMPILE-GATED `HAS_BT`**; not supported on ESP32-S2 Flipper WiFi board |
| `findmy` | **Not implemented** | Target/list-related BLE Find My monitoring | `HAS_BT`; personal tracking sensitivity |
| `blespam` | **Not implemented** | BLE advertisement spam variants | `HAS_BT`; **HIGH RISK**, disruptive/spoofing behavior; do not enable by default |
| `spoofat` | **Not implemented** | AirTag-like BLE impersonation | `HAS_BT`; **HIGH RISK** |
| `sniffskim` | **Not implemented** | BLE skimmer detection/monitoring | `HAS_BT` or relevant Bluetooth implementation; verify firmware branch and module |

## What must precede further integrations

A new adapter needs a distinct responsibility: typed input schema, exact machine-output parser, hardware/feature detection, deterministic permission checks, a bounded start/status/stop lifecycle where required, stale-state handling, failure semantics, and regression/hardware tests. Shared radio/scan state must have one owner. Do not add another AI interpreter or a wildcard CLI tunnel.

Marauder `protocolinfo` advertises maintenance-protocol capabilities only. Do not infer complete BLE, GPS, SD, upload, CSI or WiFi scan support from that response. ESP32-S2 has no Bluetooth radio; the retained Flipper BLE tools use the Flipper MCU and do not fill Marauder BLE coverage.

## Sources and provenance

See [primary-source references](SOURCES.md) and the hashes in [capabilities.json](../config/capabilities.json). The earlier inventory is a scope reference; the uploaded project/native code was used to correct its executor and saved-file-TX assumptions.
