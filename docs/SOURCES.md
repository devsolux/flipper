# Source and protocol references

Preparation date: 2026-10-21. Mutable upstream URLs below are references, not a claim that this archive pins those repositories or SDKs.

## Project references

- [flipper-mcp by Rooster Coop LLC](https://github.com/roostercoopllc/flipper-mcp) (MIT): the project this source baseline derives from; its copyright notice is kept in [LICENSE](../LICENSE)
- [ESP32 Marauder repository](https://github.com/justcallmekoko/ESP32Marauder)
- [Marauder CLI implementation, including machine protocol information](https://github.com/justcallmekoko/ESP32Marauder/blob/master/esp32_marauder/CommandLine.cpp)
- [Marauder CLI declarations](https://github.com/justcallmekoko/ESP32Marauder/blob/master/esp32_marauder/CommandLine.h)

The supplied earlier inventory identified 47 Flipper source definitions and 62 Marauder commands. Reviewing the uploaded companion corrected two important assumptions: this project uses a native FAP/custom UART executor rather than stock CLI support, and the saved-file Sub-GHz transmit handler did not actually start asynchronous radio transmission. The fresh catalog excludes that incomplete operation.

## MCP

- [Streamable HTTP transport, 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http)
- [Versioning and compatibility, 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning)
- [Base protocol: `_meta`, results and error codes, 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic)

## Rust / ESP

- [ESP Rust toolchain installation guidance](https://docs.esp-rs.org/book/installation/index.html)
- [esp-idf-svc 0.54 WebSocket client implementation](https://github.com/esp-rs/esp-idf/blob/esp-idf-svc-v0.54.3/esp-idf-svc/src/ws/client.rs)
- [esp-idf-svc 0.54 HTTP server implementation](https://github.com/esp-rs/esp-idf/blob/esp-idf-svc-v0.54.3/esp-idf-svc/src/http/server.rs)
- [esp-idf-hal 0.48 UART implementation](https://github.com/esp-rs/esp-idf/blob/esp-idf-hal-v0.48.1/esp-idf-hal/src/uart.rs)
- [esp-idf-sys build options and managed-component metadata](https://github.com/esp-rs/esp-idf/blob/esp-idf-sys-v0.39.1/esp-idf-sys/BUILD-OPTIONS.md)
- [Axum 0.8 WebSocket bounds](https://docs.rs/axum/0.8/axum/extract/ws/struct.WebSocketUpgrade.html)

These references were used to inspect callback, timeout, write and managed-component interfaces. They are not substitutes for compiling the source on the target toolchain.

## Flipper SDK

- [Official firmware/SDK repository](https://github.com/flipperdevices/flipperzero-firmware)
- [ufbt](https://github.com/flipperdevices/flipperzero-ufbt)
- [FAP application manifest parsing](https://github.com/flipperdevices/flipperzero-firmware/blob/dev/scripts/fbt/appmanifest.py)
- [FAP ELF manifest version encoding](https://github.com/flipperdevices/flipperzero-firmware/blob/dev/scripts/fbt/elfmanifest.py)
- [Native text box module](https://github.com/flipperdevices/flipperzero-firmware/blob/dev/applications/services/gui/modules/text_box.h)
- [Hardware random API](https://github.com/flipperdevices/flipperzero-firmware/blob/dev/targets/furi_hal_include/furi_hal_random.h)
- [Sub-GHz file encoder worker](https://github.com/flipperdevices/flipperzero-firmware/blob/dev/lib/subghz/subghz_file_encoder_worker.c)

The file encoder worker reads and queues pulse data; starting it alone does not replace the missing radio TX lifecycle. That is why `subghz_tx_from_file` is tracked as unimplemented rather than advertised as successful.
