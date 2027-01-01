#include "../flipper-app/wire_codec.h"
#include <assert.h>
#include <stdio.h>

static unsigned int cases;
#define CHECK(expression) do { cases++; assert(expression); } while(0)
int main(void) {
    char encoded[256], decoded[256];
    CHECK(wire_encode("literal\\n|100%\n\r\xC3\xA4", encoded, sizeof(encoded)));
    CHECK(strcmp(encoded, "literal\\n%7C100%25%0A%0D\xC3\xA4") == 0);
    strcpy(decoded, encoded); CHECK(wire_decode(decoded));
    CHECK(strcmp(decoded, "literal\\n|100%\n\r\xC3\xA4") == 0);
    char invalid[][8] = {"%", "%A", "%GG", "%00", "x\nx", "x\rx"};
    for(size_t i = 0; i < sizeof(invalid)/sizeof(invalid[0]); i++) CHECK(!wire_decode(invalid[i]));
    CHECK(!wire_encode("%%", encoded, 6)); CHECK(encoded[0] == 0);
    CHECK(wire_encode("%%", encoded, 7));
    uint32_t id = 0; const char* payload = NULL;
    CHECK(wire_parse_request("4294967295|device_info", &id, &payload));
    CHECK(id == UINT32_MAX && strcmp(payload, "device_info") == 0);
    const char* bad_ids[] = {"0|x", "-1|x", "4294967296|x", "1x|x", "1|", "|x", " 1|x", "+1|x"};
    for(size_t i=0; i<sizeof(bad_ids)/sizeof(bad_ids[0]); i++) CHECK(!wire_parse_request(bad_ids[i], &id, &payload));
    CHECK(wire_valid_path(WIRE_FILE_ROOT, true)); CHECK(!wire_valid_path(WIRE_FILE_ROOT, false));
    CHECK(wire_valid_path(WIRE_FILE_ROOT "/nested/test.txt", false));
    const char* bad_paths[] = {WIRE_FILE_ROOT "/../config.txt", WIRE_FILE_ROOT "/./x", WIRE_FILE_ROOT "/x/",
        WIRE_FILE_ROOT "//x", WIRE_FILE_ROOT "evil/x", "/ext/apps_data/flipper_mcp/config.txt", WIRE_FILE_ROOT "/with space"};
    for(size_t i=0; i<sizeof(bad_paths)/sizeof(bad_paths[0]); i++) CHECK(!wire_valid_path(bad_paths[i], true));
    WireLine line = {0};
    CHECK(wire_feed(&line, 'a') == 0); CHECK(wire_feed(&line, '\r') == 0); CHECK(wire_feed(&line, '\n') == 1);
    CHECK(strcmp(line.bytes, "a") == 0);
    for(size_t i=0;i<WIRE_MAX_LINE;i++) CHECK(wire_feed(&line, 'x') == 0);
    CHECK(wire_feed(&line, '\n') == 1); CHECK(strlen(line.bytes) == WIRE_MAX_LINE);
    for(size_t i=0;i<WIRE_MAX_LINE+20;i++) CHECK(wire_feed(&line, 'x') == 0);
    CHECK(wire_feed(&line, '\n') == -1); CHECK(wire_feed(&line, 'y') == 0);
    CHECK(wire_feed(&line, '\n') == 1 && strcmp(line.bytes, "y") == 0);
    CHECK(wire_feed(&line, 0) == 0); CHECK(wire_feed(&line, 'z') == 0); CHECK(wire_feed(&line, '\n') == -1);
    const char* config = "# local only\nwifi_ssid= test | name \r\nwifi_password=12345678\ndevice_name=flipper-mcp\nrelay_url=\nwifi_auth=wpa2\napi_token=abcd\nallowed_tools=\n";
    char file[1024], frame[2048]; strcpy(file, config);
    CHECK(wire_config_frame(file, frame, sizeof(frame)));
    CHECK(strstr(frame, "ssid= test %7C name ") != NULL);
    CHECK(strstr(frame, "password=12345678") != NULL);
    strcpy(file, config); strcat(file, "api_token=again\n"); CHECK(!wire_config_frame(file, frame, sizeof(frame)));
    strcpy(file, "wifi_ssid=only\n"); CHECK(!wire_config_frame(file, frame, sizeof(frame)));
    strcpy(file, config); CHECK(!wire_config_frame(file, frame, 20));
    uint8_t key[8]; uint32_t bits = 0;
    CHECK(wire_parse_key("0074BADE", key, &bits) && bits == 32);
    CHECK(memcmp(key, "\x00\x00\x00\x00\x00\x74\xBA\xDE", 8) == 0);
    CHECK(wire_parse_key("aBc", key, &bits) && bits == 12 && key[6] == 0x0A && key[7] == 0xBC);
    CHECK(wire_parse_key("FEDCBA9876543210", key, &bits) && bits == 64 && key[0] == 0xFE && key[7] == 0x10);
    const char* bad_keys[] = {"", "0x1", "12G4", "1 2", "11112222333344445"};
    for(size_t i=0; i<sizeof(bad_keys)/sizeof(bad_keys[0]); i++) CHECK(!wire_parse_key(bad_keys[i], key, &bits));
    /* The radio sends an address from its last byte to its first. */
    uint8_t address[6];
    const uint8_t reversed[6] = {0xFF, 0xEE, 0xdd, 0xCC, 0xbb, 0xAA};
    CHECK(wire_parse_address("AAbbCCddEEFF", address) && memcmp(address, reversed, 6) == 0);
    const char* bad_addresses[] = {"", "AABBCCDDEEF", "AABBCCDDEEFF0", "AABBCCDDEEFG", "AA:BB:CC:DD:"};
    for(size_t i=0; i<sizeof(bad_addresses)/sizeof(bad_addresses[0]); i++) CHECK(!wire_parse_address(bad_addresses[i], address));
    uint32_t hz = 0, timings[4]; float duty = 0; size_t count = 0;
    CHECK(wire_parse_ir_raw("38000 0.33 9000 4500 560", &hz, &duty, timings, 4, &count));
    CHECK(hz == 38000 && duty > 0.329f && duty < 0.331f && count == 3);
    CHECK(timings[0] == 9000 && timings[1] == 4500 && timings[2] == 560);
    CHECK(wire_parse_ir_raw("38000 0.5 1 2 3 4", &hz, &duty, timings, 4, &count) && count == 4);
    const char* bad_ir[] = {"", "38000", "38000 0.33", "38000 0.33 ", "38000 1.5 9000", "38000 0 9000", "38000 nan 9000",
        "38000 0.33 9000 -1", "38000 0.33 9000 x", "38000 0.33 9000  1", "38000 0.33 0", "38000 0.33 100001", "38000 0.33 1 2 3 4 5", "-1 0.33 9"};
    for(size_t i=0; i<sizeof(bad_ir)/sizeof(bad_ir[0]); i++) CHECK(!wire_parse_ir_raw(bad_ir[i], &hz, &duty, timings, 4, &count));
    /* Deterministic byte round trips exercise delimiters without any external fuzzing tool. */
    for(unsigned int seed=1;seed<=1024;seed++) {
        char source[64]; unsigned int state=seed;
        for(size_t i=0;i<sizeof(source)-1;i++) { state=state*1664525u+1013904223u; source[i]=(char)(1+(state%255)); }
        source[sizeof(source)-1]=0;
        CHECK(wire_encode(source, encoded, sizeof(encoded))); strcpy(decoded, encoded);
        CHECK(wire_decode(decoded)); CHECK(memcmp(source, decoded, sizeof(source)) == 0);
    }
    printf("PASS: %u codec assertions, including 1024 deterministic round trips\n", cases);
    return 0;
}
