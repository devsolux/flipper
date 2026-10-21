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
