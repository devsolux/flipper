#pragma once
/* Shared production codec. Platform-independent so it is tested with a host C compiler. */
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>

#define FLIPPER_MCP_VERSION "1.0.0"
#define WIRE_MAX_LINE 2047
#define WIRE_FILE_ROOT "/ext/apps_data/flipper_mcp/files"
#define WIRE_MAX_IR_TIMINGS 128

typedef struct {
    char bytes[WIRE_MAX_LINE + 1];
    size_t length;
    bool dropping;
} WireLine;
/* 1 = complete frame; 0 = incomplete; -1 = discarded invalid/oversized frame. */
static inline int wire_feed(WireLine* line, uint8_t byte) {
    if(byte == '\n') {
        if(line->dropping) {
            line->length = 0; line->dropping = false; line->bytes[0] = '\0'; return -1;
        }
        if(line->length && line->bytes[line->length - 1] == '\r') line->length--;
        line->bytes[line->length] = '\0';
        line->length = 0;
        return 1;
    }
    if(line->dropping) return 0;
    if(byte == 0 || line->length >= WIRE_MAX_LINE) {
        line->length = 0; line->dropping = true; return 0;
    }
    line->bytes[line->length++] = (char)byte;
    return 0;
}
static inline bool wire_encode(const char* source, char* output, size_t capacity) {
    size_t used = 0;
    static const char hex[] = "0123456789ABCDEF";
    if(!capacity) return false;
    for(size_t i = 0; source[i]; i++) {
        unsigned char byte = (unsigned char)source[i];
        bool escape = byte == '%' || byte == '|' || byte == '\n' || byte == '\r';
        size_t required = escape ? 3 : 1;
        if(used + required >= capacity) { output[0] = '\0'; return false; }
        if(escape) { output[used++] = '%'; output[used++] = hex[byte >> 4]; output[used++] = hex[byte & 15]; }
        else output[used++] = (char)byte;
    }
    output[used] = '\0'; return true;
}
static inline int wire_hex(char value) {
    if(value >= '0' && value <= '9') return value - '0';
    if(value >= 'a' && value <= 'f') return value - 'a' + 10;
    if(value >= 'A' && value <= 'F') return value - 'A' + 10;
    return -1;
}
static inline bool wire_decode(char* text) {
    size_t written = 0;
    for(size_t read = 0; text[read]; read++) {
        unsigned char byte = (unsigned char)text[read];
        if(byte == '%') {
            if(!text[read + 1] || !text[read + 2]) return false;
            int high = wire_hex(text[read + 1]), low = wire_hex(text[read + 2]);
            if(high < 0 || low < 0) return false;
            byte = (unsigned char)((high << 4) | low); read += 2;
            if(byte == 0) return false;
        } else if(byte == '\r' || byte == '\n') return false;
        text[written++] = (char)byte;
    }
    text[written] = '\0'; return true;
}
static inline bool wire_parse_request(const char* text, uint32_t* id, const char** payload) {
    uint32_t value = 0; size_t digits = 0;
    while(*text >= '0' && *text <= '9') {
        uint32_t digit = (uint32_t)(*text++ - '0');
        if(++digits > 10 || value > (UINT32_MAX - digit) / 10) return false;
        value = value * 10 + digit;
    }
    if(!digits || !value || *text != '|' || !text[1]) return false;
    *id = value; *payload = text + 1; return true;
}
/* Sub-GHz key files hold eight big-endian bytes. Each hex digit counts as four key bits. */
static inline bool wire_parse_key(const char* text, uint8_t key[8], uint32_t* bits) {
    uint64_t value = 0; size_t digits = 0;
    for(; text[digits]; digits++) {
        int nibble = wire_hex(text[digits]);
        if(nibble < 0 || digits >= 16) return false;
        value = (value << 4) | (uint64_t)nibble;
    }
    if(!digits) return false;
    for(size_t i = 0; i < 8; i++) key[i] = (uint8_t)(value >> (56 - 8 * i));
    *bits = (uint32_t)(digits * 4); return true;
}
/* Twelve hex digits of a Bluetooth address as people write it. The radio wants the last byte first. */
static inline bool wire_parse_address(const char* text, uint8_t address[6]) {
    if(strlen(text) != 12) return false;
    for(size_t i = 0; i < 6; i++) {
        int high = wire_hex(text[2 * i]), low = wire_hex(text[2 * i + 1]);
        if(high < 0 || low < 0) return false;
        address[5 - i] = (uint8_t)((high << 4) | low);
    }
    return true;
}
/* "<hz> <duty> <us> <us> ...". Not sscanf: the firmware's newlib-nano has no %f support. */
static inline bool wire_parse_ir_raw(const char* text, uint32_t* frequency, float* duty,
                                     uint32_t* timings, size_t capacity, size_t* count) {
    char* end;
    if(*text < '0' || *text > '9') return false;
    *frequency = (uint32_t)strtoul(text, &end, 10);
    if(*end != ' ' || end[1] < '0' || end[1] > '9') return false;
    *duty = strtof(end + 1, &end);
    if(!(*duty > 0.0f && *duty < 1.0f)) return false;
    *count = 0;
    while(*end == ' ') {
        const char* item = end + 1;
        if(*item < '0' || *item > '9' || *count >= capacity) return false;
        unsigned long value = strtoul(item, &end, 10);
        if(!value || value > 100000) return false;
        timings[(*count)++] = (uint32_t)value;
    }
    return *end == '\0' && *count > 0;
}
static inline bool wire_valid_path(const char* path, bool allow_root) {
    const size_t root = sizeof(WIRE_FILE_ROOT) - 1;
    size_t size = strlen(path);
    if(size > 200 || size < root || strncmp(path, WIRE_FILE_ROOT, root)) return false;
    if(size == root) return allow_root;
    if(path[root] != '/' || path[size - 1] == '/') return false;
    const char* component = path + root + 1;
    for(const char* current = component;; current++) {
        unsigned char c = (unsigned char)*current;
        if(c == '/' || c == 0) {
            size_t length = (size_t)(current - component);
            if(length == 0 || (length == 1 && component[0] == '.') ||
               (length == 2 && component[0] == '.' && component[1] == '.')) return false;
            if(!c) return true;
            component = current + 1;
        } else if(!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
                    (c >= '0' && c <= '9') || c == '_' || c == '-' || c == '.')) return false;
    }
}
/* All seven fields are mandatory; empty values are explicit, never silently inherited. */
static inline bool wire_config_frame(char* file, char* output, size_t capacity) {
    static const char* const keys[] = {"wifi_ssid", "wifi_password", "device_name", "relay_url", "wifi_auth", "api_token", "allowed_tools"};
    static const char* const wire_keys[] = {"ssid", "password", "device", "relay", "wifi_auth", "token", "allowed_tools"};
    if(capacity < 8) return false;
    strcpy(output, "CONFIG"); size_t used = 6; unsigned int seen = 0;
    char* line = file;
    while(line && *line) {
        char* next = strchr(line, '\n'); if(next) *next++ = '\0';
        size_t length = strlen(line);
        if(length && line[length - 1] == '\r') line[--length] = '\0';
        if(length && line[0] != '#') {
            char* equal = strchr(line, '='); if(!equal) return false;
            *equal++ = '\0';
            size_t index = 0;
            while(index < 7 && strcmp(line, keys[index])) index++;
            if(index == 7 || (seen & (1u << index))) return false;
            for(const unsigned char* c = (const unsigned char*)equal; *c; c++) if(*c < 32 || *c == 127) return false;
            seen |= 1u << index;
            size_t name = strlen(wire_keys[index]);
            if(used + name + 2 >= capacity) return false;
            output[used++] = '|'; memcpy(output + used, wire_keys[index], name); used += name;
            output[used++] = '=';
            if(!wire_encode(equal, output + used, capacity - used)) return false;
            used += strlen(output + used);
        }
        line = next;
    }
    return seen == 127 && used <= WIRE_MAX_LINE;
}
