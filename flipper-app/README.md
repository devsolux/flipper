# Flipper MCP companion

Native Flipper FAP for the ESP32-S2 Rust server in this workspace. Build both sides from matching source. It implements a **custom versioned UART protocol**, not a generic stock-CLI bridge.

The application owns expansion/UART while open, sends `PING|1.0.1`, exposes local status/server controls, loads the complete SD provisioning record, and dispatches only native implemented handlers. The production codec is `wire_codec.h`; its host tests are in `../tests/test_wire_codec.c`.

Provision `/ext/apps_data/flipper_mcp/config.txt` using `../config/config.example.txt`. All seven fields are required. The managed remote file root is `/ext/apps_data/flipper_mcp/files`; the configuration file itself is not remotely readable through storage tools. SD/NVS credentials are not encrypted by this application.

Build with a selected, recorded official Flipper SDK using its `ufbt`/FBT command. This update was **not** compiled against a Flipper SDK, and native API/export compatibility still needs verification. `application.fam` records 1.0.1; the binary manifest's major/minor encoding cannot represent a separate patch field.

See [architecture](../docs/ARCHITECTURE.md), [wire contracts](../docs/PROTOCOL.md), [build/release gates](../docs/BUILD.md), and [validation evidence](../VALIDATION.md). Do not add pseudo-C registration, hidden building-management aliases, raw RF C2, or unrestricted filesystem access.

Licensed under [MIT](LICENSE).
