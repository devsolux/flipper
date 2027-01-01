# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.0] - 2027-01-01

Flipper MCP lets a trusted MCP client use a Flipper Zero through its ESP32-S2 WiFi board. This version is a new start and replaces every earlier copy.

### Added

- **Server on the WiFi board:** 34 tools for the Flipper's own functions, such as Sub-GHz, infrared, RFID, NFC, iButton, Bluetooth keyboard, GPIO and files. Nine tools that only read are allowed from the start. Each of the other 25 works only after you allow it by its exact name. The server speaks MCP `2026-07-28`; clients that know only an older version cannot connect. The board uses only IPv4.
- **Companion app for the Flipper:** reads the settings from the SD card, shows the state and can stop the server.
- **Relay for clients outside your network:** connects them to one board, with separate tokens for client and board. It passes on one request at a time and never repeats one whose result is unknown. The board does not follow a redirect to another address, so its token stays with your relay.
- **`Flipper MCP.app`:** the relay in the menu bar, for Macs with Apple silicon or Intel and macOS 11 or later. The menu shows the state, names missing settings, and speaks English, German, Turkish, Spanish, French and Arabic. **About Flipper MCP** shows the version and what is new in it, without a network.
- **`flipper-mcp-relay`:** the relay as a command line program for macOS and Linux, on x86_64 and arm64.

Firmware and companion have not been tested on a real device yet. You build both from the source.

### If you have an earlier copy

- An earlier copy can also call itself 1.0.0. Board and companion then accept each other although they do not match. Build and install both again from this source, and replace the relay as well.
- If you built `Flipper MCP.app` yourself, choose **Quit**, move it to the Trash once and install this one. SoluxHub never replaces an app with the same or a lower version.
- Your settings stay valid: `relay.env` and the board's `config.txt` have the same keys as before. The Mac app keeps its file in `~/Library/Application Support/com.devsolux.flipper`, outside the app.
