/** Flipper MCP companion. Local SD provisioning, correlated UART execution.
 * This is a native SDK adapter, not a stock Flipper CLI bridge.
 * Flash together with the matching ESP firmware. See docs/PROTOCOL.md.
 */
#include <furi.h>
#include <gui/gui.h>
#include <gui/view.h>
#include <gui/view_dispatcher.h>
#include <gui/modules/submenu.h>
#include <gui/modules/text_box.h>
#include <gui/elements.h>
#include <input/input.h>
#include <storage/storage.h>
#include <notification/notification.h>
#include <notification/notification_messages.h>
#include <expansion/expansion.h>
#include <furi_hal_serial.h>
#include <furi_hal_serial_control.h>
#include <furi_hal_version.h>
#include <furi_hal_power.h>
#include <furi_hal_gpio.h>
#include <furi_hal_resources.h>
#include <furi_hal_rtc.h>
#include <furi_hal_random.h>
#include <bt/bt_service/bt.h>
#include <furi_hal_bt.h>
#include <furi_hal_usb_hid.h>
#include <extra_profiles/hid_profile.h>
#include "hid_usage_keyboard.h"
#include <toolbox/version.h>

/* RF tool includes */
#include <infrared/encoder_decoder/infrared.h>
#include <infrared/worker/infrared_transmit.h>
#include <ibutton/ibutton_worker.h>
#include <ibutton/ibutton_key.h>
#include <ibutton/ibutton_protocols.h>
#include <lfrfid/lfrfid_worker.h>
#include <lfrfid/protocols/lfrfid_protocols.h>
#include <lfrfid/lfrfid_dict_file.h>
#include <toolbox/protocols/protocol_dict.h>
#include <nfc/nfc.h>
#include <nfc/nfc_scanner.h>
#include <nfc/nfc_device.h>
#include <nfc/nfc_poller.h>
#include <nfc/nfc_listener.h>
#include <nfc/protocols/nfc_protocol.h>
#include <subghz/devices/devices.h>
#include <subghz/devices/cc1101_int/cc1101_int_interconnect.h>
#include <subghz/transmitter.h>
#include <flipper_format/flipper_format.h>
#include <subghz/receiver.h>
#include <subghz/environment.h>
#include <subghz/subghz_protocol_registry.h>



#include <string.h>
#include <stdio.h>
#include <stdlib.h>


#include <stdatomic.h>
#include "wire_codec.h"
#define TAG "FlipperMCP"
#define DATA_DIR EXT_PATH("apps_data/flipper_mcp")
#define CONFIG_FILE EXT_PATH("apps_data/flipper_mcp/config.txt")
#define TEXT_BUF_LEN 1536
#define UART_BAUD_RATE 115200

typedef struct {
    Gui* gui;
    ViewDispatcher* view_dispatcher;
    Submenu* menu;
    TextBox* text_box;
    Storage* storage;
    Expansion* expansion;
    FuriHalSerialHandle* serial_handle;
    FuriThread* uart_worker;
    FuriStreamBuffer* rx_stream;
    FuriMutex* data_mutex;
    FuriMutex* tx_mutex;
    atomic_bool running;
    atomic_bool rx_overflow;
    bool showing_text;
    char display[TEXT_BUF_LEN];
    char status[TEXT_BUF_LEN];
    char logs[TEXT_BUF_LEN];
    char tools[TEXT_BUF_LEN];
    char ack[128];
    bool ack_received;
    bool log_snapshot_starts;
    FuriHalBleProfileBase* ble_hid_profile;
    Bt* bt_held;
} FlipperMcpApp;

static void uart_send(FlipperMcpApp* app, const char* line) {
    size_t length = strlen(line);
    if(length > WIRE_MAX_LINE || strchr(line, '\n') || strchr(line, '\r')) return;
    furi_mutex_acquire(app->tx_mutex, FuriWaitForever);
    furi_hal_serial_tx(app->serial_handle, (const uint8_t*)line, length);
    const uint8_t newline = '\n';
    furi_hal_serial_tx(app->serial_handle, &newline, 1);
    furi_mutex_release(app->tx_mutex);
}
static void uart_reply(FlipperMcpApp* app, uint32_t id, bool ok, const char* text) {
    char* frame = malloc(WIRE_MAX_LINE + 1);
    if(!frame) return; // Peer times out and quarantines; never report false success.
    int prefix = snprintf(frame, WIRE_MAX_LINE + 1, "%s|%lu|", ok ? "CLI_OK" : "CLI_ERR", (unsigned long)id);
    if(prefix > 0 && wire_encode(text, frame + prefix, WIRE_MAX_LINE + 1 - (size_t)prefix)) uart_send(app, frame);
    free(frame);
}
static void uart_rx_cb(FuriHalSerialHandle* handle, FuriHalSerialRxEvent event, void* context) {
    FlipperMcpApp* app = context;
    if(event == FuriHalSerialRxEventData) {
        uint8_t byte = furi_hal_serial_async_rx(handle);
        if(furi_stream_buffer_send(app->rx_stream, &byte, 1, 0) != 1) atomic_store(&app->rx_overflow, true);
    }
}

// -- CLI relay: GPIO pin lookup table -----------------------------------------

typedef struct {
    const char* name;
    const GpioPin* pin;
} GpioPinEntry;

static const GpioPinEntry mcp_gpio_pins[] = {
    {"PA7", &gpio_ext_pa7},
    {"PA6", &gpio_ext_pa6},
    {"PA4", &gpio_ext_pa4},
    {"PB3", &gpio_ext_pb3},
    {"PB2", &gpio_ext_pb2},
    {"PC3", &gpio_ext_pc3},
    {"PC1", &gpio_ext_pc1},
    {"PC0", &gpio_ext_pc0},
};
#define MCP_GPIO_PIN_COUNT (sizeof(mcp_gpio_pins) / sizeof(mcp_gpio_pins[0]))

static const GpioPin* gpio_lookup(const char* name) {
    for(size_t i = 0; i < MCP_GPIO_PIN_COUNT; i++) {
        if(strcasecmp(mcp_gpio_pins[i].name, name) == 0) {
            return mcp_gpio_pins[i].pin;
        }
    }
    return NULL;
}

// -- CLI relay: command handlers -----------------------------------------------

static bool cmd_device_info(char* result, size_t result_size) {
    const Version* fw_ver = furi_hal_version_get_firmware_version();
    const char* branch = fw_ver ? version_get_gitbranch(fw_ver) : NULL;
    const char* build_date = fw_ver ? version_get_builddate(fw_ver) : NULL;
    const char* fw_version = fw_ver ? version_get_version(fw_ver) : NULL;
    snprintf(
        result,
        result_size,
        "name: %s\nhw_version: %d\nhw_target: %d\nfw_version: %s\nfw_branch: %s\nfw_build_date: %s",
        furi_hal_version_get_name_ptr() ? furi_hal_version_get_name_ptr() : "unknown",
        furi_hal_version_get_hw_version(),
        furi_hal_version_get_hw_target(),
        fw_version ? fw_version : "unknown",
        branch ? branch : "unknown",
        build_date ? build_date : "unknown");
    return true;
}

static bool cmd_power_info(char* result, size_t result_size) {
    snprintf(
        result,
        result_size,
        "battery_voltage: %.2fV\nbattery_current: %.1fmA\nbattery_temp: %.1fC\ncharging: %s\ncharge_pct: %d%%\nusb_connected: %s",
        (double)furi_hal_power_get_battery_voltage(FuriHalPowerICFuelGauge),
        (double)furi_hal_power_get_battery_current(FuriHalPowerICFuelGauge),
        (double)furi_hal_power_get_battery_temperature(FuriHalPowerICFuelGauge),
        furi_hal_power_is_charging() ? "yes" : "no",
        furi_hal_power_get_pct(),
        /* Same threshold as the firmware power service. OTG is the 5 V output, not USB input. */
        furi_hal_power_get_usb_voltage() >= 4.5f ? "yes" : "no");
    return true;
}

static bool cmd_free(char* result, size_t result_size) {
    snprintf(
        result,
        result_size,
        "free_heap: %zu\ntotal_heap: %zu",
        memmgr_get_free_heap(),
        memmgr_get_total_heap());
    return true;
}

static bool cmd_uptime(char* result, size_t result_size) {
    uint32_t ticks = furi_get_tick();
    uint32_t secs = ticks / 1000;
    uint32_t mins = secs / 60;
    uint32_t hours = mins / 60;
    snprintf(
        result,
        result_size,
        "uptime: %luh %lum %lus (%lu ticks)",
        (unsigned long)hours,
        (unsigned long)(mins % 60),
        (unsigned long)(secs % 60),
        (unsigned long)ticks);
    return true;
}

static bool cmd_gpio(const char* subcmd, char* result, size_t result_size) {
    /* Parse: "set PA7 1", "read PA7", "mode PA7 1" */
    char action[16] = {0};
    char pin_name[8] = {0};
    int value = 0;

    int parsed = sscanf(subcmd, "%15s %7s %d", action, pin_name, &value);
    if(parsed < 2) {
        snprintf(result, result_size, "Usage: gpio <set|read|mode> <pin> [value]");
        return false;
    }

    const GpioPin* pin = gpio_lookup(pin_name);
    if(!pin) {
        snprintf(
            result,
            result_size,
            "Unknown pin: %s\nValid: PA7,PA6,PA4,PB3,PB2,PC3,PC1,PC0",
            pin_name);
        return false;
    }

    if(strcmp(action, "set") == 0) {
        if(parsed < 3) {
            snprintf(result, result_size, "Usage: gpio set <pin> <0|1>");
            return false;
        }
        furi_hal_gpio_init(pin, GpioModeOutputPushPull, GpioPullNo, GpioSpeedLow);
        furi_hal_gpio_write(pin, value != 0);
        snprintf(result, result_size, "%s = %d", pin_name, value != 0);
        return true;
    } else if(strcmp(action, "read") == 0) {
        /* Reading must not silently change an output pin to input. */
        bool state = furi_hal_gpio_read(pin);
        snprintf(result, result_size, "%s = %d", pin_name, state ? 1 : 0);
        return true;
    } else if(strcmp(action, "mode") == 0) {
        if(parsed < 3) {
            snprintf(result, result_size, "Usage: gpio mode <pin> <0=in|1=out>");
            return false;
        }
        if(value == 0) {
            furi_hal_gpio_init(pin, GpioModeInput, GpioPullNo, GpioSpeedLow);
        } else {
            furi_hal_gpio_init(pin, GpioModeOutputPushPull, GpioPullNo, GpioSpeedLow);
        }
        snprintf(result, result_size, "%s mode = %s", pin_name, value ? "output" : "input");
        return true;
    } else {
        snprintf(result, result_size, "Unknown gpio action: %s (use set/read/mode)", action);
        return false;
    }
}

static bool cmd_storage(FlipperMcpApp* app, const char* subcmd, char* result, size_t capacity) {
    char action[16] = {0}, path[256] = {0}, extra[2] = {0};
    if(sscanf(subcmd, "%15s %255s %1s", action, path, extra) != 2 || !wire_valid_path(path, true)) {
        snprintf(result, capacity, "Invalid storage path or arguments"); return false;
    }
    if(strcmp(action, "read") == 0) {
        File* file = storage_file_alloc(app->storage);
        bool ok = storage_file_open(file, path, FSAM_READ, FSOM_OPEN_EXISTING);
        if(ok) {
            uint64_t size = storage_file_size(file);
            ok = size < capacity;
            if(ok) {
                size_t read = storage_file_read(file, result, (size_t)size);
                ok = read == size && memchr(result, '\0', read) == NULL;
                result[read] = '\0';
            }
            storage_file_close(file);
        }
        storage_file_free(file);
        if(!ok) snprintf(result, capacity, "Read failed: text only, at most 511 bytes; no truncation performed");
        return ok;
    }
    if(strcmp(action, "list") == 0) {
        File* directory = storage_file_alloc(app->storage);
        if(!storage_dir_open(directory, path)) {
            storage_file_free(directory); snprintf(result, capacity, "Directory unavailable"); return false;
        }
        size_t used = 0; bool ok = true; FileInfo info; char name[256];
        while(storage_dir_read(directory, &info, name, sizeof(name))) {
            int written = snprintf(result + used, capacity - used, "%s%s %lu\n",
                (info.flags & FSF_DIRECTORY) ? "[D] " : "", name, (unsigned long)info.size);
            if(written < 0 || (size_t)written >= capacity - used) { ok = false; break; }
            used += (size_t)written;
        }
        storage_dir_close(directory); storage_file_free(directory);
        if(!ok) snprintf(result, capacity, "Directory listing exceeds 511-byte response limit");
        else if(!used) snprintf(result, capacity, "(empty directory)");
        return ok;
    }
    if(strcmp(action, "stat") == 0) {
        FileInfo info;
        if(storage_common_stat(app->storage, path, &info) != FSE_OK) {
            snprintf(result, capacity, "Path unavailable"); return false;
        }
        snprintf(result, capacity, "path: %s\nsize: %lu\ntype: %s", path,
            (unsigned long)info.size, (info.flags & FSF_DIRECTORY) ? "directory" : "file"); return true;
    }
    if(strcmp(action, "remove") == 0) {
        if(!wire_valid_path(path, false)) { snprintf(result, capacity, "Cannot remove sandbox root"); return false; }
        bool ok = storage_common_remove(app->storage, path) == FSE_OK;
        snprintf(result, capacity, "%s", ok ? "Removed" : "Remove failed"); return ok;
    }
    snprintf(result, capacity, "Unsupported storage action"); return false;
}

// -- BLE helper tables and functions ------------------------------------------

/** Parse a hex string "0201061A..." into a byte array.
 *  Returns the number of bytes parsed, or -1 on error. */
static int hex_to_bytes(const char* hex, uint8_t* out, size_t max_len) {
    size_t hex_len = strlen(hex);
    if(hex_len % 2 != 0) return -1;
    size_t byte_count = hex_len / 2;
    if(byte_count > max_len || byte_count == 0) return -1;
    for(size_t i = 0; i < byte_count; i++) {
        char byte_str[3] = {hex[i * 2], hex[i * 2 + 1], '\0'};
        char* endptr;
        unsigned long val = strtoul(byte_str, &endptr, 16);
        if(*endptr != '\0') return -1;
        out[i] = (uint8_t)val;
    }
    return (int)byte_count;
}

/** ASCII-to-HID key mapping: [ascii - 0x20] = { hid_keycode, needs_shift }
 *  US keyboard layout (standard for HID injection). */
typedef struct {
    uint8_t keycode;
    bool shift;
} AsciiToHid;

static const AsciiToHid ascii_hid_map[95] = {
    /* 0x20 ' ' */ {HID_KEYBOARD_SPACEBAR, false},
    /* 0x21 '!' */ {HID_KEYBOARD_1, true},
    /* 0x22 '"' */ {HID_KEYBOARD_APOSTROPHE, true},
    /* 0x23 '#' */ {HID_KEYBOARD_3, true},
    /* 0x24 '$' */ {HID_KEYBOARD_4, true},
    /* 0x25 '%' */ {HID_KEYBOARD_5, true},
    /* 0x26 '&' */ {HID_KEYBOARD_7, true},
    /* 0x27 ''' */ {HID_KEYBOARD_APOSTROPHE, false},
    /* 0x28 '(' */ {HID_KEYBOARD_9, true},
    /* 0x29 ')' */ {HID_KEYBOARD_0, true},
    /* 0x2A '*' */ {HID_KEYBOARD_8, true},
    /* 0x2B '+' */ {HID_KEYBOARD_EQUAL_SIGN, true},
    /* 0x2C ',' */ {HID_KEYBOARD_COMMA, false},
    /* 0x2D '-' */ {HID_KEYBOARD_MINUS, false},
    /* 0x2E '.' */ {HID_KEYBOARD_DOT, false},
    /* 0x2F '/' */ {HID_KEYBOARD_SLASH, false},
    /* 0x30-0x39: '0'-'9' */
    {HID_KEYBOARD_0, false}, {HID_KEYBOARD_1, false}, {HID_KEYBOARD_2, false},
    {HID_KEYBOARD_3, false}, {HID_KEYBOARD_4, false}, {HID_KEYBOARD_5, false},
    {HID_KEYBOARD_6, false}, {HID_KEYBOARD_7, false}, {HID_KEYBOARD_8, false},
    {HID_KEYBOARD_9, false},
    /* 0x3A ':' */ {HID_KEYBOARD_SEMICOLON, true},
    /* 0x3B ';' */ {HID_KEYBOARD_SEMICOLON, false},
    /* 0x3C '<' */ {HID_KEYBOARD_COMMA, true},
    /* 0x3D '=' */ {HID_KEYBOARD_EQUAL_SIGN, false},
    /* 0x3E '>' */ {HID_KEYBOARD_DOT, true},
    /* 0x3F '?' */ {HID_KEYBOARD_SLASH, true},
    /* 0x40 '@' */ {HID_KEYBOARD_2, true},
    /* 0x41-0x5A: 'A'-'Z' (shifted) */
    {HID_KEYBOARD_A, true}, {HID_KEYBOARD_B, true}, {HID_KEYBOARD_C, true},
    {HID_KEYBOARD_D, true}, {HID_KEYBOARD_E, true}, {HID_KEYBOARD_F, true},
    {HID_KEYBOARD_G, true}, {HID_KEYBOARD_H, true}, {HID_KEYBOARD_I, true},
    {HID_KEYBOARD_J, true}, {HID_KEYBOARD_K, true}, {HID_KEYBOARD_L, true},
    {HID_KEYBOARD_M, true}, {HID_KEYBOARD_N, true}, {HID_KEYBOARD_O, true},
    {HID_KEYBOARD_P, true}, {HID_KEYBOARD_Q, true}, {HID_KEYBOARD_R, true},
    {HID_KEYBOARD_S, true}, {HID_KEYBOARD_T, true}, {HID_KEYBOARD_U, true},
    {HID_KEYBOARD_V, true}, {HID_KEYBOARD_W, true}, {HID_KEYBOARD_X, true},
    {HID_KEYBOARD_Y, true}, {HID_KEYBOARD_Z, true},
    /* 0x5B '[' */ {HID_KEYBOARD_OPEN_BRACKET, false},
    /* 0x5C '\' */ {HID_KEYBOARD_BACKSLASH, false},
    /* 0x5D ']' */ {HID_KEYBOARD_CLOSE_BRACKET, false},
    /* 0x5E '^' */ {HID_KEYBOARD_6, true},
    /* 0x5F '_' */ {HID_KEYBOARD_MINUS, true},
    /* 0x60 '`' */ {HID_KEYBOARD_GRAVE_ACCENT, false},
    /* 0x61-0x7A: 'a'-'z' (unshifted) */
    {HID_KEYBOARD_A, false}, {HID_KEYBOARD_B, false}, {HID_KEYBOARD_C, false},
    {HID_KEYBOARD_D, false}, {HID_KEYBOARD_E, false}, {HID_KEYBOARD_F, false},
    {HID_KEYBOARD_G, false}, {HID_KEYBOARD_H, false}, {HID_KEYBOARD_I, false},
    {HID_KEYBOARD_J, false}, {HID_KEYBOARD_K, false}, {HID_KEYBOARD_L, false},
    {HID_KEYBOARD_M, false}, {HID_KEYBOARD_N, false}, {HID_KEYBOARD_O, false},
    {HID_KEYBOARD_P, false}, {HID_KEYBOARD_Q, false}, {HID_KEYBOARD_R, false},
    {HID_KEYBOARD_S, false}, {HID_KEYBOARD_T, false}, {HID_KEYBOARD_U, false},
    {HID_KEYBOARD_V, false}, {HID_KEYBOARD_W, false}, {HID_KEYBOARD_X, false},
    {HID_KEYBOARD_Y, false}, {HID_KEYBOARD_Z, false},
    /* 0x7B '{' */ {HID_KEYBOARD_OPEN_BRACKET, true},
    /* 0x7C '|' */ {HID_KEYBOARD_BACKSLASH, true},
    /* 0x7D '}' */ {HID_KEYBOARD_CLOSE_BRACKET, true},
    /* 0x7E '~' */ {HID_KEYBOARD_GRAVE_ACCENT, true},
};

typedef struct {
    const char* name;
    uint16_t keycode;
} KeyEntry;

static const KeyEntry special_keys[] = {
    {"ENTER", HID_KEYBOARD_RETURN},
    {"RETURN", HID_KEYBOARD_RETURN},
    {"TAB", HID_KEYBOARD_TAB},
    {"ESC", HID_KEYBOARD_ESCAPE},
    {"ESCAPE", HID_KEYBOARD_ESCAPE},
    {"SPACE", HID_KEYBOARD_SPACEBAR},
    {"BACKSPACE", HID_KEYBOARD_DELETE},
    {"DELETE", HID_KEYBOARD_DELETE_FORWARD},
    {"INSERT", HID_KEYBOARD_INSERT},
    {"HOME", HID_KEYBOARD_HOME},
    {"END", HID_KEYBOARD_END},
    {"PAGEUP", HID_KEYBOARD_PAGE_UP},
    {"PAGEDOWN", HID_KEYBOARD_PAGE_DOWN},
    {"UP", HID_KEYBOARD_UP_ARROW},
    {"DOWN", HID_KEYBOARD_DOWN_ARROW},
    {"LEFT", HID_KEYBOARD_LEFT_ARROW},
    {"RIGHT", HID_KEYBOARD_RIGHT_ARROW},
    {"F1", HID_KEYBOARD_F1}, {"F2", HID_KEYBOARD_F2}, {"F3", HID_KEYBOARD_F3},
    {"F4", HID_KEYBOARD_F4}, {"F5", HID_KEYBOARD_F5}, {"F6", HID_KEYBOARD_F6},
    {"F7", HID_KEYBOARD_F7}, {"F8", HID_KEYBOARD_F8}, {"F9", HID_KEYBOARD_F9},
    {"F10", HID_KEYBOARD_F10}, {"F11", HID_KEYBOARD_F11}, {"F12", HID_KEYBOARD_F12},
    {"PRINTSCREEN", HID_KEYBOARD_PRINT_SCREEN},
    {"CAPSLOCK", HID_KEYBOARD_CAPS_LOCK},
    {"SCROLLLOCK", HID_KEYBOARD_SCROLL_LOCK},
    {"NUMLOCK", HID_KEYPAD_NUMLOCK},
    {"PAUSE", HID_KEYBOARD_PAUSE},
};
#define SPECIAL_KEY_COUNT (sizeof(special_keys) / sizeof(special_keys[0]))

/* Modifiers travel in the report's modifier byte (KEY_MOD_*), not as ordinary key codes. */
static const KeyEntry modifier_keys[] = {
    {"CTRL", KEY_MOD_LEFT_CTRL},
    {"CONTROL", KEY_MOD_LEFT_CTRL},
    {"SHIFT", KEY_MOD_LEFT_SHIFT},
    {"ALT", KEY_MOD_LEFT_ALT},
    {"GUI", KEY_MOD_LEFT_GUI},
    {"WIN", KEY_MOD_LEFT_GUI},
    {"WINDOWS", KEY_MOD_LEFT_GUI},
    {"META", KEY_MOD_LEFT_GUI},
    {"LCTRL", KEY_MOD_LEFT_CTRL},
    {"LSHIFT", KEY_MOD_LEFT_SHIFT},
    {"LALT", KEY_MOD_LEFT_ALT},
    {"LGUI", KEY_MOD_LEFT_GUI},
    {"RCTRL", KEY_MOD_RIGHT_CTRL},
    {"RSHIFT", KEY_MOD_RIGHT_SHIFT},
    {"RALT", KEY_MOD_RIGHT_ALT},
    {"RGUI", KEY_MOD_RIGHT_GUI},
};
#define MODIFIER_KEY_COUNT (sizeof(modifier_keys) / sizeof(modifier_keys[0]))

static uint16_t lookup_special_key(const char* name) {
    for(size_t i = 0; i < SPECIAL_KEY_COUNT; i++) {
        if(strcasecmp(special_keys[i].name, name) == 0) return special_keys[i].keycode;
    }
    return 0;
}

static uint16_t lookup_modifier(const char* name) {
    for(size_t i = 0; i < MODIFIER_KEY_COUNT; i++) {
        if(strcasecmp(modifier_keys[i].name, name) == 0) return modifier_keys[i].keycode;
    }
    return 0;
}

static bool cmd_ble(FlipperMcpApp* app, const char* subcmd, char* result, size_t result_size) {
    /* ---- ble info ---- */
    if(strcmp(subcmd, "info") == 0) {
        bool alive = furi_hal_bt_is_alive();
        bool active = furi_hal_bt_is_active();
        bool beacon_active = furi_hal_bt_extra_beacon_is_active();
        FuriHalBtStack stack = furi_hal_bt_get_radio_stack();
        const char* stack_str = "Unknown";
        if(stack == FuriHalBtStackLight) stack_str = "Light";
        else if(stack == FuriHalBtStackFull) stack_str = "Full";

        FuriString* dump = furi_string_alloc();
        furi_hal_bt_dump_state(dump);

        snprintf(
            result,
            result_size,
            "bt_alive: %s\nbt_active: %s\nradio_stack: %s\n"
            "extra_beacon: %s\nhid_active: %s\n%s",
            alive ? "yes" : "no",
            active ? "yes" : "no",
            stack_str,
            beacon_active ? "yes" : "no",
            app->ble_hid_profile ? "yes" : "no",
            furi_string_get_cstr(dump));
        furi_string_free(dump);
        return true;

    /* ---- ble beacon <hex_data> [--mac X] [--interval N] [--power N] ---- */
    } else if(strncmp(subcmd, "beacon ", 7) == 0) {
        const char* args_str = subcmd + 7;
        char hex_data[64] = {0};
        sscanf(args_str, "%63s", hex_data);

        uint8_t adv_data[EXTRA_BEACON_MAX_DATA_SIZE];
        int data_len = hex_to_bytes(hex_data, adv_data, EXTRA_BEACON_MAX_DATA_SIZE);
        if(data_len < 1) {
            snprintf(result, result_size, "Invalid hex data (1-31 bytes required)");
            return false;
        }

        uint16_t interval = 100;
        uint8_t mac[EXTRA_BEACON_MAC_ADDR_SIZE];
        furi_hal_random_fill_buf(mac, sizeof(mac));
        mac[5] |= 0xC0; /* BLE static-random address, not a spoofed vendor identity. */
        bool custom_mac = false;

        const char* p;
        if((p = strstr(args_str, "--interval ")) != NULL) {
            interval = (uint16_t)atoi(p + 11);
            if(interval < 20) interval = 20;
            if(interval > 10240) interval = 10240;
        }
        if((p = strstr(args_str, "--mac ")) != NULL) {
            char mac_hex[14] = {0};
            sscanf(p + 6, "%13s", mac_hex);
            custom_mac = wire_parse_address(mac_hex, mac);
            if(!custom_mac) {
                snprintf(result, result_size, "Invalid Bluetooth address");
                return false;
            }
        }

        if(furi_hal_bt_extra_beacon_is_active()) {
            furi_hal_bt_extra_beacon_stop();
        }

        GapExtraBeaconConfig config = {
            .min_adv_interval_ms = interval,
            .max_adv_interval_ms = interval,
            .adv_channel_map = GapAdvChannelMapAll,
            .adv_power_level = GapAdvPowerLevel_0dBm,
            .address_type = custom_mac ? GapAddressTypePublic : GapAddressTypeRandom,
        };
        memcpy(config.address, mac, EXTRA_BEACON_MAC_ADDR_SIZE);

        if(!furi_hal_bt_extra_beacon_set_config(&config)) {
            snprintf(result, result_size, "Failed to set beacon config");
            return false;
        }
        if(!furi_hal_bt_extra_beacon_set_data(adv_data, (uint8_t)data_len)) {
            snprintf(result, result_size, "Failed to set beacon data");
            return false;
        }
        if(!furi_hal_bt_extra_beacon_start()) {
            snprintf(result, result_size, "Failed to start beacon");
            return false;
        }

        snprintf(
            result,
            result_size,
            "Beacon started\ndata: %d bytes\ninterval: %dms\n"
            "mac: %02X:%02X:%02X:%02X:%02X:%02X",
            data_len,
            interval,
            mac[5], mac[4], mac[3], mac[2], mac[1], mac[0]);
        return true;

    /* ---- ble beacon_stop ---- */
    } else if(strcmp(subcmd, "beacon_stop") == 0) {
        if(furi_hal_bt_extra_beacon_is_active()) {
            furi_hal_bt_extra_beacon_stop();
        }
        snprintf(result, result_size, "Beacon stopped");
        return true;

    /* ---- ble hid_start [--name X] ---- */
    } else if(strncmp(subcmd, "hid_start", 9) == 0) {
        if(app->ble_hid_profile) {
            snprintf(result, result_size, "HID profile already active");
            return false;
        }

        char name[9] = "FlpMCP";
        const char* name_arg = strstr(subcmd, "--name ");
        if(name_arg) sscanf(name_arg + 7, "%8s", name);

        BleProfileHidParams params = {
            .device_name_prefix = name,
            .mac_xor = 0,
        };

        Bt* bt = furi_record_open(RECORD_BT);
        app->bt_held = bt;

        app->ble_hid_profile =
            bt_profile_start(bt, ble_profile_hid, (FuriHalBleProfileParams)&params);
        if(!app->ble_hid_profile) {
            furi_record_close(RECORD_BT);
            app->bt_held = NULL;
            snprintf(result, result_size, "Failed to start HID profile");
            return false;
        }

        snprintf(
            result,
            result_size,
            "BLE HID started as '%s'\n"
            "WARNING: Mobile app disconnected.\n"
            "Target must pair to Flipper.\n"
            "Use ble_hid_stop to restore.",
            name);
        return true;

    /* ---- ble hid_type <text> [--delay N] ---- */
    } else if(strncmp(subcmd, "hid_type ", 9) == 0) {
        if(!app->ble_hid_profile) {
            snprintf(result, result_size, "HID not active. Call ble_hid_start first.");
            return false;
        }

        const char* text = subcmd + 9;
        int delay_ms = 30;
        const char* delay_arg = strstr(text, " --delay ");
        size_t text_len;
        if(delay_arg) {
            text_len = (size_t)(delay_arg - text);
            delay_ms = atoi(delay_arg + 9);
            if(delay_ms < 1) delay_ms = 1;
            if(delay_ms > 500) delay_ms = 500;
        } else {
            text_len = strlen(text);
        }

        if(text_len > 200 || text_len * (size_t)(2 * delay_ms + 5) > 10000) {
            snprintf(result, result_size, "Typing exceeds duration or length bound"); return false;
        }
        size_t typed = 0;
        for(size_t i = 0; i < text_len; i++) {
            char c = text[i];
            /* Handle escaped \n as ENTER */
            if(c == '\\' && i + 1 < text_len && text[i + 1] == 'n') {
                ble_profile_hid_kb_press(app->ble_hid_profile, HID_KEYBOARD_RETURN);
                furi_delay_ms(delay_ms);
                ble_profile_hid_kb_release(app->ble_hid_profile, HID_KEYBOARD_RETURN);
                furi_delay_ms(delay_ms);
                i++; /* skip 'n' */
                typed++;
                continue;
            }
            if(c < 0x20 || c > 0x7E) continue; /* skip non-printable */

            const AsciiToHid* entry = &ascii_hid_map[c - 0x20];
            uint16_t key = entry->keycode | (entry->shift ? KEY_MOD_LEFT_SHIFT : 0);
            ble_profile_hid_kb_press(app->ble_hid_profile, key);
            furi_delay_ms(delay_ms);
            ble_profile_hid_kb_release(app->ble_hid_profile, key);
            furi_delay_ms(delay_ms);
            typed++;
        }

        ble_profile_hid_kb_release_all(app->ble_hid_profile);
        snprintf(result, result_size, "Typed %zu characters (delay: %dms)", typed, delay_ms);
        return true;

    /* ---- ble hid_press <KEY_COMBO> ---- */
    } else if(strncmp(subcmd, "hid_press ", 10) == 0) {
        if(!app->ble_hid_profile) {
            snprintf(result, result_size, "HID not active. Call ble_hid_start first.");
            return false;
        }

        const char* combo = subcmd + 10;
        uint16_t modifiers = 0;
        uint16_t main_key = 0;

        /* Split on '+' manually (strtok_r not in Flipper SDK) */
        const char* p = combo;
        while(*p) {
            while(*p == ' ' || *p == '+') p++;
            if(!*p) break;
            const char* tok_start = p;
            while(*p && *p != '+') p++;
            /* trim trailing spaces */
            const char* tok_end = p;
            while(tok_end > tok_start && *(tok_end - 1) == ' ') tok_end--;
            size_t tok_len = tok_end - tok_start;
            if(tok_len == 0) continue;

            char token[32];
            if(tok_len >= sizeof(token)) tok_len = sizeof(token) - 1;
            memcpy(token, tok_start, tok_len);
            token[tok_len] = '\0';

            uint16_t mod = lookup_modifier(token);
            if(mod) {
                modifiers |= mod;
            } else {
                if(main_key) {
                    snprintf(result, result_size, "Only one non-modifier key is supported");
                    return false;
                }
                uint16_t special = lookup_special_key(token);
                if(special) {
                    main_key = special;
                } else if(tok_len == 1 && token[0] >= 0x20 && token[0] <= 0x7E) {
                    const AsciiToHid* entry = &ascii_hid_map[(uint8_t)token[0] - 0x20];
                    main_key = entry->keycode;
                    if(entry->shift) modifiers |= KEY_MOD_LEFT_SHIFT;
                } else {
                    snprintf(result, result_size, "Unknown key: %s", token);
                    return false;
                }
            }
        }

        uint16_t key = main_key | modifiers;
        if(!key) {
            snprintf(result, result_size, "No key given");
            return false;
        }
        ble_profile_hid_kb_press(app->ble_hid_profile, key);
        furi_delay_ms(50);
        ble_profile_hid_kb_release(app->ble_hid_profile, key);

        snprintf(result, result_size, "Key pressed: %s", combo);
        return true;

    /* ---- ble hid_mouse [dx] [dy] [--button X] [--action X] [--scroll N] ---- */
    } else if(strncmp(subcmd, "hid_mouse", 9) == 0) {
        if(!app->ble_hid_profile) {
            snprintf(result, result_size, "HID not active. Call ble_hid_start first.");
            return false;
        }

        const char* args_str = subcmd + 9;
        int dx = 0, dy = 0, scroll = 0;
        char button[8] = {0};
        char action[8] = "click";

        sscanf(args_str, " %d %d", &dx, &dy);
        const char* p;
        if((p = strstr(args_str, "--button ")) != NULL) sscanf(p + 9, "%7s", button);
        if((p = strstr(args_str, "--action ")) != NULL) sscanf(p + 9, "%7s", action);
        if((p = strstr(args_str, "--scroll ")) != NULL) scroll = atoi(p + 9);

        if(dx > 127) dx = 127;
        if(dx < -128) dx = -128;
        if(dy > 127) dy = 127;
        if(dy < -128) dy = -128;
        if(scroll > 127) scroll = 127;
        if(scroll < -128) scroll = -128;

        if(dx != 0 || dy != 0) {
            ble_profile_hid_mouse_move(app->ble_hid_profile, (int8_t)dx, (int8_t)dy);
        }

        if(button[0]) {
            uint8_t btn = 0;
            if(strcasecmp(button, "LEFT") == 0) btn = 1;
            else if(strcasecmp(button, "RIGHT") == 0) btn = 2;
            else if(strcasecmp(button, "MIDDLE") == 0) btn = 4;

            if(btn) {
                if(strcmp(action, "click") == 0) {
                    ble_profile_hid_mouse_press(app->ble_hid_profile, btn);
                    furi_delay_ms(50);
                    ble_profile_hid_mouse_release(app->ble_hid_profile, btn);
                } else if(strcmp(action, "press") == 0) {
                    ble_profile_hid_mouse_press(app->ble_hid_profile, btn);
                } else if(strcmp(action, "release") == 0) {
                    ble_profile_hid_mouse_release(app->ble_hid_profile, btn);
                }
            }
        }

        if(scroll != 0) {
            ble_profile_hid_mouse_scroll(app->ble_hid_profile, (int8_t)scroll);
        }

        snprintf(
            result,
            result_size,
            "Mouse: dx=%d dy=%d btn=%s act=%s scroll=%d",
            dx, dy, button[0] ? button : "none", action, scroll);
        return true;

    /* ---- ble hid_stop ---- */
    } else if(strcmp(subcmd, "hid_stop") == 0) {
        if(!app->ble_hid_profile) {
            snprintf(result, result_size, "HID not active");
            return true; /* idempotent */
        }

        ble_profile_hid_kb_release_all(app->ble_hid_profile);
        ble_profile_hid_mouse_release_all(app->ble_hid_profile);

        if(app->bt_held) {
            bt_profile_restore_default(app->bt_held);
            furi_record_close(RECORD_BT);
            app->bt_held = NULL;
        }
        app->ble_hid_profile = NULL;

        snprintf(result, result_size, "BLE HID stopped. Default BT profile restored.");
        return true;

    } else {
        snprintf(
            result,
            result_size,
            "Unknown BLE command: %.40s\n"
            "Valid: info, beacon, beacon_stop, hid_start, hid_type, hid_press, hid_mouse, hid_stop",
            subcmd);
        return false;
    }
}

// -- Infrared handler ---------------------------------------------------------

static bool cmd_ir(const char* subcmd, char* result, size_t result_size) {
    if(strncmp(subcmd, "tx ", 3) == 0) {
        char protocol_name[32] = {0};
        uint32_t address = 0;
        uint32_t command = 0;
        int repeat = 1;

        int parsed = sscanf(subcmd + 3, "%31s %lx %lx %d", protocol_name, &address, &command, &repeat);
        if(parsed < 3) {
            snprintf(result, result_size, "Usage: ir tx <protocol> <address_hex> <command_hex> [repeat]");
            return false;
        }
        if(repeat < 1) repeat = 1;
        if(repeat > 20) repeat = 20;

        InfraredProtocol proto = infrared_get_protocol_by_name(protocol_name);
        if(proto == InfraredProtocolUnknown) {
            snprintf(result, result_size, "Unknown IR protocol: %s", protocol_name);
            return false;
        }

        InfraredMessage msg = {
            .protocol = proto,
            .address = address,
            .command = command,
            .repeat = false,
        };

        infrared_send(&msg, repeat);
        snprintf(
            result,
            result_size,
            "IR TX: %s addr=0x%lX cmd=0x%lX repeat=%d",
            protocol_name,
            address,
            command,
            repeat);
        return true;

    } else if(strncmp(subcmd, "tx_raw ", 7) == 0) {
        /* ir tx_raw <frequency> <duty_cycle> <mark> <space> <mark> ... */
        uint32_t frequency = 0;
        float duty_cycle = 0.0f;
        uint32_t timings[WIRE_MAX_IR_TIMINGS];
        size_t count = 0;
        if(!wire_parse_ir_raw(
               subcmd + 7, &frequency, &duty_cycle, timings, WIRE_MAX_IR_TIMINGS, &count)) {
            snprintf(result, result_size, "Usage: ir tx_raw <freq_hz> <duty_cycle> <timing1> <timing2> ...");
            return false;
        }

        infrared_send_raw_ext(timings, count, true, frequency, duty_cycle);
        snprintf(result, result_size, "IR TX raw: %zu timings at %luHz", count, frequency);
        return true;

    } else {
        snprintf(result, result_size, "Unknown ir command. Valid: tx, tx_raw");
        return false;
    }
}

// -- iButton handler ----------------------------------------------------------

typedef struct {
    FuriSemaphore* sem;
    bool success;
} IButtonReadCtx;

static void ibutton_read_cb(void* context) {
    IButtonReadCtx* ctx = context;
    ctx->success = true;
    furi_semaphore_release(ctx->sem);
}

static bool cmd_ibutton(FlipperMcpApp* app, const char* subcmd, char* result, size_t result_size) {
    if(strncmp(subcmd, "read", 4) == 0) {
        iButtonProtocols* protocols = ibutton_protocols_alloc();
        size_t max_size = ibutton_protocols_get_max_data_size(protocols);
        iButtonKey* key = ibutton_key_alloc(max_size);
        iButtonWorker* worker = ibutton_worker_alloc(protocols);
        bool saved = true; /* A failed save must not be reported as success. */

        IButtonReadCtx ctx = {
            .sem = furi_semaphore_alloc(1, 0),
            .success = false,
        };

        ibutton_worker_read_set_callback(worker, ibutton_read_cb, &ctx);
        ibutton_worker_start_thread(worker);
        ibutton_worker_read_start(worker, key);

        FuriStatus status = furi_semaphore_acquire(ctx.sem, 10000);
        ibutton_worker_stop(worker);
        ibutton_worker_stop_thread(worker);

        if(status == FuriStatusOk && ctx.success) {
            FuriString* uid_str = furi_string_alloc();
            ibutton_protocols_render_uid(protocols, key, uid_str);
            iButtonProtocolId proto_id = ibutton_key_get_protocol_id(key);
            const char* proto_name = ibutton_protocols_get_name(protocols, proto_id);
            snprintf(
                result,
                result_size,
                "iButton read OK\nprotocol: %s\nuid: %s",
                proto_name ? proto_name : "unknown",
                furi_string_get_cstr(uid_str));
            furi_string_free(uid_str);

            /* If subcmd is "read_and_save <path>", also save the key */
            if(strncmp(subcmd, "read_and_save ", 14) == 0) {
                const char* path = subcmd + 14;
                saved = ibutton_protocols_save(protocols, key, path);
                size_t len = strlen(result);
                snprintf(
                    result + len,
                    result_size - len,
                    "\n%s: %s",
                    saved ? "saved" : "save FAILED",
                    path);
            }
        } else {
            snprintf(result, result_size, "iButton read timeout — no key detected within 10s");
        }

        furi_semaphore_free(ctx.sem);
        ibutton_worker_free(worker);
        ibutton_key_free(key);
        ibutton_protocols_free(protocols);
        return status == FuriStatusOk && ctx.success && saved;

    } else if(strncmp(subcmd, "emulate ", 8) == 0) {
        const char* path = subcmd + 8;
        iButtonProtocols* protocols = ibutton_protocols_alloc();
        size_t max_size = ibutton_protocols_get_max_data_size(protocols);
        iButtonKey* key = ibutton_key_alloc(max_size);

        if(!ibutton_protocols_load(protocols, key, path)) {
            snprintf(result, result_size, "Failed to load iButton file: %s", path);
            ibutton_key_free(key);
            ibutton_protocols_free(protocols);
            return false;
        }

        ibutton_protocols_emulate_start(protocols, key);
        furi_delay_ms(10000); /* Emulate for 10 seconds */
        ibutton_protocols_emulate_stop(protocols, key);

        iButtonProtocolId proto_id = ibutton_key_get_protocol_id(key);
        const char* proto_name = ibutton_protocols_get_name(protocols, proto_id);
        snprintf(
            result,
            result_size,
            "iButton emulate done (10s): %s from %s",
            proto_name ? proto_name : "unknown",
            path);

        ibutton_key_free(key);
        ibutton_protocols_free(protocols);
        return true;

    } else {
        snprintf(
            result,
            result_size,
            "Unknown ikey command: %.40s\nValid: read, read_and_save <path>, emulate <path>",
            subcmd);
        return false;
    }

    UNUSED(app);
}

// -- RFID handler -------------------------------------------------------------

typedef struct {
    FuriSemaphore* sem;
    LFRFIDWorkerReadResult read_result;
    ProtocolId protocol;
} RfidReadCtx;

static void rfid_read_cb(LFRFIDWorkerReadResult result, ProtocolId protocol, void* context) {
    RfidReadCtx* ctx = context;
    ctx->read_result = result;
    ctx->protocol = protocol;
    if(result == LFRFIDWorkerReadDone) {
        furi_semaphore_release(ctx->sem);
    }
}

static bool cmd_rfid(FlipperMcpApp* app, const char* subcmd, char* result, size_t result_size) {
    if(strncmp(subcmd, "read", 4) == 0) {
        ProtocolDict* dict = protocol_dict_alloc(lfrfid_protocols, LFRFIDProtocolMax);
        LFRFIDWorker* worker = lfrfid_worker_alloc(dict);
        bool saved = true; /* A failed save must not be reported as success. */

        RfidReadCtx ctx = {
            .sem = furi_semaphore_alloc(1, 0),
            .read_result = -1,
            .protocol = PROTOCOL_NO,
        };

        lfrfid_worker_start_thread(worker);
        lfrfid_worker_read_start(worker, LFRFIDWorkerReadTypeAuto, rfid_read_cb, &ctx);

        FuriStatus status = furi_semaphore_acquire(ctx.sem, 10000);
        lfrfid_worker_stop(worker);
        lfrfid_worker_stop_thread(worker);

        if(status == FuriStatusOk && ctx.protocol != PROTOCOL_NO) {
            FuriString* uid_str = furi_string_alloc();
            FuriString* data_str = furi_string_alloc();
            protocol_dict_render_uid(dict, uid_str, ctx.protocol);
            protocol_dict_render_data(dict, data_str, ctx.protocol);
            const char* name = protocol_dict_get_name(dict, ctx.protocol);
            snprintf(
                result,
                result_size,
                "RFID read OK\nprotocol: %s\nuid: %s\ndata: %s",
                name ? name : "unknown",
                furi_string_get_cstr(uid_str),
                furi_string_get_cstr(data_str));
            furi_string_free(uid_str);
            furi_string_free(data_str);

            /* If subcmd is "read_and_save <path>", also save */
            if(strncmp(subcmd, "read_and_save ", 14) == 0) {
                const char* path = subcmd + 14;
                saved = lfrfid_dict_file_save(dict, ctx.protocol, path);
                size_t len = strlen(result);
                snprintf(
                    result + len,
                    result_size - len,
                    "\n%s: %s",
                    saved ? "saved" : "save FAILED",
                    path);
            }
        } else {
            snprintf(result, result_size, "RFID read timeout — no tag detected within 10s");
        }

        furi_semaphore_free(ctx.sem);
        lfrfid_worker_free(worker);
        protocol_dict_free(dict);
        return status == FuriStatusOk && ctx.protocol != PROTOCOL_NO && saved;

    } else if(strncmp(subcmd, "emulate ", 8) == 0) {
        const char* path = subcmd + 8;
        ProtocolDict* dict = protocol_dict_alloc(lfrfid_protocols, LFRFIDProtocolMax);
        ProtocolId proto = lfrfid_dict_file_load(dict, path);
        if(proto == PROTOCOL_NO) {
            snprintf(result, result_size, "Failed to load RFID file: %s", path);
            protocol_dict_free(dict);
            return false;
        }

        LFRFIDWorker* worker = lfrfid_worker_alloc(dict);
        lfrfid_worker_start_thread(worker);
        lfrfid_worker_emulate_start(worker, (LFRFIDProtocol)proto);

        furi_delay_ms(10000); /* Emulate for 10 seconds */

        lfrfid_worker_stop(worker);
        lfrfid_worker_stop_thread(worker);

        const char* name = protocol_dict_get_name(dict, proto);
        snprintf(
            result,
            result_size,
            "RFID emulate done (10s): %s from %s",
            name ? name : "unknown",
            path);

        lfrfid_worker_free(worker);
        protocol_dict_free(dict);
        return true;

    } else {
        snprintf(
            result,
            result_size,
            "Unknown rfid command: %.40s\nValid: read, read_and_save <path>, emulate <path>",
            subcmd);
        return false;
    }

    UNUSED(app);
}

// -- NFC handler --------------------------------------------------------------

typedef struct {
    FuriSemaphore* sem;
    NfcProtocol detected_protocols[NfcProtocolNum];
    size_t detected_count;
} NfcScanCtx;

static void nfc_scan_cb(NfcScannerEvent event, void* context) {
    NfcScanCtx* ctx = context;
    if(event.type == NfcScannerEventTypeDetected) {
        ctx->detected_count =
            event.data.protocol_num > NfcProtocolNum ? NfcProtocolNum : event.data.protocol_num;
        for(size_t i = 0; i < ctx->detected_count; i++) {
            ctx->detected_protocols[i] = event.data.protocols[i];
        }
        furi_semaphore_release(ctx->sem);
    }
}

/* The firmware has a listener for these protocols only. For any other, such as MIFARE DESFire,
 * nfc_listener_alloc() crashes the whole Flipper. */
static bool nfc_can_emulate(NfcProtocol protocol) {
    switch(protocol) {
    case NfcProtocolIso14443_3a:
    case NfcProtocolIso14443_4a:
    case NfcProtocolIso15693_3:
    case NfcProtocolFelica:
    case NfcProtocolMfUltralight:
    case NfcProtocolMfClassic:
    case NfcProtocolSlix:
        return true;
    default:
        return false;
    }
}

static bool cmd_nfc(FlipperMcpApp* app, const char* subcmd, char* result, size_t result_size) {
    if(strncmp(subcmd, "detect", 6) == 0) {
        Nfc* nfc = nfc_alloc();
        NfcScanner* scanner = nfc_scanner_alloc(nfc);

        NfcScanCtx ctx = {
            .sem = furi_semaphore_alloc(1, 0),
            .detected_count = 0,
        };

        nfc_scanner_start(scanner, nfc_scan_cb, &ctx);
        FuriStatus status = furi_semaphore_acquire(ctx.sem, 10000);
        nfc_scanner_stop(scanner);

        if(status == FuriStatusOk && ctx.detected_count > 0) {
            int off = snprintf(result, result_size, "NFC detected %zu protocol(s):", ctx.detected_count);
            for(size_t i = 0; i < ctx.detected_count && off < (int)result_size - 1; i++) {
                const char* name = nfc_device_get_protocol_name(ctx.detected_protocols[i]);
                off += snprintf(
                    result + off,
                    result_size - off,
                    "\n  - %s",
                    name ? name : "unknown");
            }
        } else {
            snprintf(result, result_size, "NFC detect timeout — no tag found within 10s");
        }

        furi_semaphore_free(ctx.sem);
        nfc_scanner_free(scanner);
        nfc_free(nfc);
        return (status == FuriStatusOk && ctx.detected_count > 0);

    } else if(strncmp(subcmd, "emulate ", 8) == 0) {
        const char* path = subcmd + 8;
        NfcDevice* device = nfc_device_alloc();

        if(!nfc_device_load(device, path)) {
            snprintf(result, result_size, "Failed to load NFC file: %s", path);
            nfc_device_free(device);
            return false;
        }

        NfcProtocol proto = nfc_device_get_protocol(device);
        const char* name = nfc_device_get_protocol_name(proto);
        if(!nfc_can_emulate(proto)) {
            snprintf(result, result_size, "The Flipper cannot emulate %s", name ? name : "this tag");
            nfc_device_free(device);
            return false;
        }

        Nfc* nfc = nfc_alloc();
        NfcListener* listener = nfc_listener_alloc(
            nfc, proto, nfc_device_get_data(device, proto));

        nfc_listener_start(listener, NULL, NULL);
        furi_delay_ms(30000); /* Emulate for 30 seconds */
        nfc_listener_stop(listener);

        snprintf(
            result,
            result_size,
            "NFC emulate done (30s): %s from %s",
            name ? name : "unknown",
            path);

        nfc_listener_free(listener);
        nfc_free(nfc);
        nfc_device_free(device);
        return true;

    } else {
        snprintf(
            result,
            result_size,
            "Unknown nfc command: %.40s\nValid: detect, emulate <path>",
            subcmd);
        return false;
    }

    UNUSED(app);
}

// -- SubGHz handler -----------------------------------------------------------

typedef struct {
    FuriString* decoded_text;
    bool got_signal;
} SubGhzRxCtx;

/* Called by the decoder in the worker thread, never from the capture interrupt. */
static void subghz_rx_callback(
    SubGhzReceiver* recv,
    SubGhzProtocolDecoderBase* decoder,
    void* ctx_ptr) {
    UNUSED(recv);
    SubGhzRxCtx* rctx = ctx_ptr;
    if(!rctx->got_signal) {
        rctx->got_signal = true;
        subghz_protocol_decoder_base_get_string(decoder, rctx->decoded_text);
    }
}

typedef struct {
    FuriStreamBuffer* stream;
    volatile bool overrun;
} SubGhzCapture;

/* Timer interrupt: only queue the pulse. Decoding allocates, which crashes in an interrupt. */
static void subghz_capture_cb(bool level, uint32_t duration, void* context) {
    SubGhzCapture* capture = context;
    LevelDuration pulse =
        capture->overrun ? level_duration_reset() : level_duration_make(level, duration);
    capture->overrun =
        furi_stream_buffer_send(capture->stream, &pulse, sizeof(pulse), 0) != sizeof(pulse);
}

/* Loading a preset resets the radio, so the frequency must be set after it. */
static void subghz_radio_start(const SubGhzDevice* device, uint32_t frequency) {
    subghz_devices_begin(device);
    subghz_devices_reset(device);
    subghz_devices_load_preset(device, FuriHalSubGhzPresetOok650Async, NULL);
    subghz_devices_set_frequency(device, frequency);
    furi_hal_power_suppress_charge_enter();
}

static void subghz_radio_stop(const SubGhzDevice* device) {
    subghz_devices_sleep(device);
    subghz_devices_end(device);
    furi_hal_power_suppress_charge_exit();
}

static bool cmd_subghz(FlipperMcpApp* app, const char* subcmd, char* result, size_t result_size) {
    UNUSED(app);
    if(strncmp(subcmd, "tx ", 3) == 0) {
        /* tx <protocol> <key_hex> <frequency> */
        char protocol_name[32] = {0};
        char key_hex[32] = {0};
        uint32_t frequency = 0;

        int parsed = sscanf(subcmd + 3, "%31s %31s %lu", protocol_name, key_hex, &frequency);
        if(parsed < 3) {
            snprintf(result, result_size, "Usage: subghz tx <protocol> <key_hex> <frequency>");
            return false;
        }
        uint8_t key[8];
        uint32_t bit_count = 0;
        if(!wire_parse_key(key_hex, key, &bit_count)) {
            snprintf(result, result_size, "Key must be 1-16 hex digits");
            return false;
        }

        subghz_devices_init();
        const SubGhzDevice* device = subghz_devices_get_by_name(SUBGHZ_DEVICE_CC1101_INT_NAME);
        if(!device) {
            snprintf(result, result_size, "Failed to init CC1101");
            subghz_devices_deinit();
            return false;
        }

        if(!subghz_devices_is_frequency_valid(device, frequency)) {
            snprintf(result, result_size, "Invalid frequency: %lu", frequency);
            subghz_devices_deinit();
            return false;
        }

        SubGhzEnvironment* env = subghz_environment_alloc();
        subghz_environment_set_protocol_registry(env, &subghz_protocol_registry);

        SubGhzTransmitter* transmitter =
            subghz_transmitter_alloc_init(env, protocol_name);
        if(!transmitter) {
            snprintf(result, result_size, "Unknown SubGHz protocol: %s", protocol_name);
            subghz_environment_free(env);
            subghz_devices_deinit();
            return false;
        }

        /* Build a FlipperFormat in memory with the key data */
        FlipperFormat* ff = flipper_format_string_alloc();
        flipper_format_write_header_cstr(ff, "Flipper SubGhz Key File", 1);
        flipper_format_write_uint32(ff, "Frequency", &frequency, 1);
        const char* preset_name = "FuriHalSubGhzPresetOok650Async";
        flipper_format_write_string_cstr(ff, "Preset", preset_name);
        flipper_format_write_string_cstr(ff, "Protocol", protocol_name);

        flipper_format_write_uint32(ff, "Bit", &bit_count, 1);
        flipper_format_write_hex(ff, "Key", key, sizeof(key));
        if(strcmp(protocol_name, "Princeton") == 0) {
            uint32_t te = 403; /* Pulse length in us, required; the firmware CLI's default. */
            flipper_format_write_uint32(ff, "TE", &te, 1);
        }
        flipper_format_rewind(ff);

        SubGhzProtocolStatus status = subghz_transmitter_deserialize(transmitter, ff);
        flipper_format_free(ff);

        if(status != SubGhzProtocolStatusOk) {
            snprintf(result, result_size, "Failed to build TX signal (status=%d)", (int)status);
            subghz_transmitter_free(transmitter);
            subghz_environment_free(env);
            subghz_devices_deinit();
            return false;
        }

        subghz_radio_start(device, frequency);
        /* False when the region settings do not allow transmitting on this frequency. */
        bool started = subghz_devices_start_async_tx(device, subghz_transmitter_yield, transmitter);

        /* Wait for TX completion or timeout */
        bool timed_out = false;
        if(started) {
            uint32_t start = furi_get_tick();
            while(!subghz_devices_is_async_complete_tx(device)) {
                furi_delay_ms(10);
                if(furi_get_tick() - start > furi_ms_to_ticks(5000)) { timed_out = true; break; }
            }
            subghz_devices_stop_async_tx(device);
        }

        subghz_radio_stop(device);
        subghz_devices_deinit();
        subghz_transmitter_free(transmitter);
        subghz_environment_free(env);

        if(!started) {
            snprintf(result, result_size, "TX at %lu Hz is not allowed by the region settings", frequency);
            return false;
        }
        if(timed_out) { snprintf(result, result_size, "SubGHz TX timed out; outcome incomplete"); return false; }
        snprintf(
            result,
            result_size,
            "SubGHz TX: %s key=%s freq=%lu bit=%lu",
            protocol_name,
            key_hex,
            frequency,
            bit_count);
        return true;

    } else if(strncmp(subcmd, "rx ", 3) == 0) {
        /* rx <frequency> [duration_ms] */
        uint32_t frequency = 0;
        uint32_t duration_ms = 5000;

        sscanf(subcmd + 3, "%lu %lu", &frequency, &duration_ms);
        if(frequency == 0) {
            snprintf(result, result_size, "Usage: subghz rx <frequency> [duration_ms]");
            return false;
        }
        if(duration_ms < 100) duration_ms = 100;
        if(duration_ms > 10000) duration_ms = 10000;

        subghz_devices_init();
        const SubGhzDevice* device = subghz_devices_get_by_name(SUBGHZ_DEVICE_CC1101_INT_NAME);
        if(!device) {
            snprintf(result, result_size, "Failed to init CC1101");
            subghz_devices_deinit();
            return false;
        }

        if(!subghz_devices_is_frequency_valid(device, frequency)) {
            snprintf(result, result_size, "Invalid frequency: %lu", frequency);
            subghz_devices_deinit();
            return false;
        }

        SubGhzEnvironment* env = subghz_environment_alloc();
        subghz_environment_set_protocol_registry(env, &subghz_protocol_registry);
        /* Without a file name, the decoders of CAME Atomo and Alutech AT-4N read address 0 when such a
         * remote is received, which crashes the whole Flipper. A missing file is harmless. */
        subghz_environment_set_came_atomo_rainbow_table_file_name(env, SUBGHZ_CAME_ATOMO_DIR_NAME);
        subghz_environment_set_alutech_at_4n_rainbow_table_file_name(
            env, SUBGHZ_ALUTECH_AT_4N_DIR_NAME);
        subghz_environment_set_nice_flor_s_rainbow_table_file_name(env, SUBGHZ_NICE_FLOR_S_DIR_NAME);

        SubGhzReceiver* receiver = subghz_receiver_alloc_init(env);
        subghz_receiver_set_filter(receiver, SubGhzProtocolFlag_Decodable);

        SubGhzRxCtx rx_ctx = {
            .decoded_text = furi_string_alloc(),
            .got_signal = false,
        };

        subghz_receiver_set_rx_callback(receiver, subghz_rx_callback, &rx_ctx);

        SubGhzCapture capture = {
            .stream = furi_stream_buffer_alloc(sizeof(LevelDuration) * 1024, sizeof(LevelDuration)),
            .overrun = false,
        };

        subghz_radio_start(device, frequency);
        subghz_devices_start_async_rx(device, subghz_capture_cb, &capture);

        uint32_t start = furi_get_tick();
        while(!rx_ctx.got_signal && furi_get_tick() - start < furi_ms_to_ticks(duration_ms)) {
            LevelDuration pulse;
            if(furi_stream_buffer_receive(capture.stream, &pulse, sizeof(pulse), 10) != sizeof(pulse))
                continue;
            if(level_duration_is_reset(pulse)) {
                subghz_receiver_reset(receiver);
            } else {
                subghz_receiver_decode(
                    receiver, level_duration_get_level(pulse), level_duration_get_duration(pulse));
            }
        }

        subghz_devices_stop_async_rx(device);
        subghz_radio_stop(device);
        furi_stream_buffer_free(capture.stream);

        if(rx_ctx.got_signal) {
            snprintf(
                result,
                result_size,
                "SubGHz RX at %luHz:\n%s",
                frequency,
                furi_string_get_cstr(rx_ctx.decoded_text));
        } else {
            snprintf(
                result,
                result_size,
                "SubGHz RX at %luHz: no signal decoded within %lums",
                frequency,
                duration_ms);
        }

        furi_string_free(rx_ctx.decoded_text);
        subghz_receiver_free(receiver);
        subghz_devices_deinit();
        subghz_environment_free(env);
        return rx_ctx.got_signal;

    } else {
        snprintf(
            result,
            result_size,
            "Unknown subghz command: %.40s\nValid: tx, rx",
            subcmd);
        return false;
    }

    UNUSED(app);
}


static void cli_dispatch(FlipperMcpApp* app, uint32_t id, const char* command) {
    char result[512] = {0}; bool ok = false;
    if(strchr(command, '|') || strchr(command, '\r') || strchr(command, '\n')) {
        uart_reply(app, id, false, "Invalid command frame"); return;
    }
    if(strcmp(command, "device_info") == 0) ok = cmd_device_info(result, sizeof(result));
    else if(strcmp(command, "power info") == 0) ok = cmd_power_info(result, sizeof(result));
    else if(strcmp(command, "power off") == 0) {
        uart_reply(app, id, true, "Power-off requested; final state cannot be confirmed");
        furi_delay_ms(100); furi_hal_power_off(); return;
    } else if(strcmp(command, "power reboot") == 0) {
        uart_reply(app, id, true, "Reboot requested; final state cannot be confirmed");
        furi_delay_ms(100); furi_hal_power_reset(); return;
    } else if(strncmp(command, "gpio ", 5) == 0) ok = cmd_gpio(command + 5, result, sizeof(result));
    else if(strncmp(command, "storage ", 8) == 0) ok = cmd_storage(app, command + 8, result, sizeof(result));
    else if(strncmp(command, "ble ", 4) == 0) ok = cmd_ble(app, command + 4, result, sizeof(result));
    else if(strncmp(command, "ir ", 3) == 0) ok = cmd_ir(command + 3, result, sizeof(result));
    else if(strncmp(command, "ikey ", 5) == 0) ok = cmd_ibutton(app, command + 5, result, sizeof(result));
    else if(strncmp(command, "rfid ", 5) == 0) ok = cmd_rfid(app, command + 5, result, sizeof(result));
    else if(strncmp(command, "nfc ", 4) == 0) ok = cmd_nfc(app, command + 4, result, sizeof(result));
    else if(strncmp(command, "subghz ", 7) == 0) ok = cmd_subghz(app, command + 7, result, sizeof(result));
    else if(strcmp(command, "free") == 0) ok = cmd_free(result, sizeof(result));
    else if(strcmp(command, "uptime") == 0) ok = cmd_uptime(result, sizeof(result));
    else snprintf(result, sizeof(result), "Unsupported command");
    uart_reply(app, id, ok, result);
}
static void handle_write_file(FlipperMcpApp* app, uint32_t id, const char* payload) {
    char* copy = malloc(strlen(payload) + 1);
    if(!copy) { uart_reply(app, id, false, "Allocation failed"); return; }
    strcpy(copy, payload);
    char* separator = strchr(copy, '|');
    bool ok = false;
    if(separator) {
        *separator++ = '\0';
        if(wire_valid_path(copy, false) && wire_decode(separator) && strlen(separator) <= 256) {
            File* file = storage_file_alloc(app->storage);
            if(storage_file_open(file, copy, FSAM_WRITE, FSOM_CREATE_ALWAYS)) {
                size_t length = strlen(separator);
                ok = storage_file_write(file, separator, length) == length;
                storage_file_close(file);
            }
            storage_file_free(file);
        }
    }
    free(copy);
    uart_reply(app, id, ok, ok ? "Text file written" : "Write failed; partial file may exist");
}
static void uart_parse_line(FlipperMcpApp* app, char* line) {
    uint32_t id; const char* payload;
    if(strncmp(line, "CLI|", 4) == 0) {
        if(wire_parse_request(line + 4, &id, &payload)) cli_dispatch(app, id, payload);
        return;
    }
    if(strncmp(line, "WRITE_FILE|", 11) == 0) {
        if(wire_parse_request(line + 11, &id, &payload)) handle_write_file(app, id, payload);
        return;
    }
    furi_mutex_acquire(app->data_mutex, FuriWaitForever);
    if(strncmp(line, "STATUS|", 7) == 0) {
        strlcpy(app->status, line + 7, sizeof(app->status));
        for(char* c = app->status; *c; c++) if(*c == '|') *c = '\n';
        app->log_snapshot_starts = true; // The board resends its whole log after each status.
    } else if(strncmp(line, "TOOLS|", 6) == 0) {
        strlcpy(app->tools, line + 6, sizeof(app->tools));
        for(char* c = app->tools; *c; c++) if(*c == ',') *c = '\n';
    } else if(strncmp(line, "LOG|", 4) == 0 && wire_decode(line + 4)) {
        if(app->log_snapshot_starts) { app->logs[0] = '\0'; app->log_snapshot_starts = false; }
        size_t used = strlen(app->logs), length = strlen(line + 4);
        if(length + 2 < sizeof(app->logs)) {
            if(used + length + 2 >= sizeof(app->logs)) { app->logs[0] = '\0'; used = 0; }
            memcpy(app->logs + used, line + 4, length);
            strcpy(app->logs + used + length, "\n");
        }
    } else if(strncmp(line, "ACK|", 4) == 0 && strlen(line + 4) < sizeof(app->ack)) {
        strcpy(app->ack, line + 4); app->ack_received = true;
    } else if(strcmp(line, "PONG|1.0.0") == 0 && !app->status[0]) {
        strcpy(app->status, "Board connected. Load SD configuration if required.");
    }
    furi_mutex_release(app->data_mutex);
}
static int32_t uart_worker_thread(void* context) {
    FlipperMcpApp* app = context;
    WireLine line = {0}; uint32_t last_ping = 0;
    while(atomic_load(&app->running)) {
        uint8_t byte;
        if(furi_stream_buffer_receive(app->rx_stream, &byte, 1, 100)) {
            if(atomic_exchange(&app->rx_overflow, false)) { line.length = 0; line.dropping = true; }
            if(wire_feed(&line, byte) == 1) uart_parse_line(app, line.bytes);
        }
        uint32_t now = furi_get_tick();
        if((uint32_t)(now - last_ping) >= furi_ms_to_ticks(2000)) {
            // Always repeat the handshake: the ESP may reboot while the FAP stays open.
            uart_send(app, "PING|" FLIPPER_MCP_VERSION); last_ping = now;
        }
    }
    return 0;
}
/* Local operator commands are acknowledged before the UI reports success. */
static void send_and_wait(FlipperMcpApp* app, const char* frame, const char* command) {
    furi_mutex_acquire(app->data_mutex, FuriWaitForever);
    app->ack_received = false; app->ack[0] = '\0';
    furi_mutex_release(app->data_mutex);
    uart_send(app, frame);
    char expected[64]; snprintf(expected, sizeof(expected), "cmd=%s|result=", command);
    for(unsigned int step = 0; step < 120; step++) {
        furi_delay_ms(50);
        furi_mutex_acquire(app->data_mutex, FuriWaitForever);
        bool received = app->ack_received && strncmp(app->ack, expected, strlen(expected)) == 0;
        if(received) {
            const char* result = app->ack + strlen(expected);
            snprintf(app->display, sizeof(app->display), "%s: %s%s", command, result,
                strcmp(command, "config") == 0 && strcmp(result, "ok") == 0 ? "\nReboot Board to apply. Server is stopped until reboot." : "");
        }
        furi_mutex_release(app->data_mutex);
        if(received) return;
    }
    snprintf(app->display, sizeof(app->display), "%s: no acknowledgement. Outcome unknown; not retried. Check board status.", command);
}
static void load_sd_config(FlipperMcpApp* app) {
    char* file_text = malloc(WIRE_MAX_LINE + 1);
    char* frame = malloc(WIRE_MAX_LINE + 1);
    if(!file_text || !frame) { free(file_text); free(frame); strcpy(app->display, "Not enough memory"); return; }
    File* file = storage_file_alloc(app->storage);
    bool valid = storage_file_open(file, CONFIG_FILE, FSAM_READ, FSOM_OPEN_EXISTING);
    if(valid) {
        uint64_t size = storage_file_size(file);
        valid = size > 0 && size <= WIRE_MAX_LINE;
        if(valid) {
            size_t read = storage_file_read(file, file_text, (size_t)size);
            valid = read == size && memchr(file_text, '\0', read) == NULL;
            file_text[read] = '\0';
        }
        storage_file_close(file);
    }
    storage_file_free(file);
    if(valid) valid = wire_config_frame(file_text, frame, WIRE_MAX_LINE + 1);
    if(valid) send_and_wait(app, frame, "config");
    else strcpy(app->display, "Invalid or missing config.txt. Use config/config.example.txt. All seven keys required; max 2047 bytes. Never include real credentials in logs or bug reports.");
    memset(file_text, 0, WIRE_MAX_LINE + 1); memset(frame, 0, WIRE_MAX_LINE + 1);
    free(file_text); free(frame);
}
static void menu_callback(void* context, uint32_t index) {
    FlipperMcpApp* app = context;
    if(index <= 2) {
        furi_mutex_acquire(app->data_mutex, FuriWaitForever);
        const char* source = index == 0 ? app->status : index == 1 ? app->tools : app->logs;
        snprintf(app->display, sizeof(app->display), "%s", *source ? source : "No data yet");
        furi_mutex_release(app->data_mutex);
    } else if(index == 3) load_sd_config(app);
    else {
        const char* commands[] = {"start", "stop", "restart", "refresh_tools", "reboot"};
        if(index < 4 || index > 8) return;
        char frame[64]; snprintf(frame, sizeof(frame), "CMD|%s", commands[index - 4]);
        send_and_wait(app, frame, commands[index - 4]);
    }
    text_box_set_text(app->text_box, app->display);
    app->showing_text = true;
    view_dispatcher_switch_to_view(app->view_dispatcher, 1);
}
static bool navigation_back(void* context) {
    FlipperMcpApp* app = context;
    if(app->showing_text) {
        app->showing_text = false; view_dispatcher_switch_to_view(app->view_dispatcher, 0);
    } else view_dispatcher_stop(app->view_dispatcher);
    return true;
}
int32_t flipper_mcp_app(void* argument) {
    UNUSED(argument);
    FlipperMcpApp* app = calloc(1, sizeof(FlipperMcpApp)); furi_check(app);
    atomic_init(&app->running, true); atomic_init(&app->rx_overflow, false);
    app->gui = furi_record_open(RECORD_GUI);
    app->storage = furi_record_open(RECORD_STORAGE);
    storage_simply_mkdir(app->storage, DATA_DIR);
    storage_simply_mkdir(app->storage, WIRE_FILE_ROOT);
    app->data_mutex = furi_mutex_alloc(FuriMutexTypeNormal);
    app->tx_mutex = furi_mutex_alloc(FuriMutexTypeNormal);
    app->rx_stream = furi_stream_buffer_alloc(4096, 1);
    app->expansion = furi_record_open(RECORD_EXPANSION); expansion_disable(app->expansion);
    app->serial_handle = furi_hal_serial_control_acquire(FuriHalSerialIdUsart); furi_check(app->serial_handle);
    furi_hal_serial_init(app->serial_handle, UART_BAUD_RATE);
    furi_hal_serial_async_rx_start(app->serial_handle, uart_rx_cb, app, false);
    app->uart_worker = furi_thread_alloc_ex("McpUart", 8192, uart_worker_thread, app);
    furi_thread_start(app->uart_worker);
    app->view_dispatcher = view_dispatcher_alloc();
    view_dispatcher_set_event_callback_context(app->view_dispatcher, app);
    view_dispatcher_set_navigation_event_callback(app->view_dispatcher, navigation_back);
    view_dispatcher_attach_to_gui(app->view_dispatcher, app->gui, ViewDispatcherTypeFullscreen);
    app->menu = submenu_alloc(); submenu_set_header(app->menu, "Flipper MCP " FLIPPER_MCP_VERSION);
    const char* labels[] = {"Status", "Tools", "Logs", "Load SD Config", "Start", "Stop", "Restart", "Refresh Tools", "Reboot Board"};
    for(uint32_t i = 0; i < 9; i++) submenu_add_item(app->menu, labels[i], i, menu_callback, app);
    app->text_box = text_box_alloc();
    view_dispatcher_add_view(app->view_dispatcher, 0, submenu_get_view(app->menu));
    view_dispatcher_add_view(app->view_dispatcher, 1, text_box_get_view(app->text_box));
    view_dispatcher_switch_to_view(app->view_dispatcher, 0);
    view_dispatcher_run(app->view_dispatcher);
    // Stop the worker BEFORE freeing GUI, BLE, storage or protocol state.
    atomic_store(&app->running, false);
    furi_thread_join(app->uart_worker);
    furi_hal_serial_async_rx_stop(app->serial_handle);
    furi_thread_free(app->uart_worker);
    if(app->ble_hid_profile) {
        ble_profile_hid_kb_release_all(app->ble_hid_profile);
        ble_profile_hid_mouse_release_all(app->ble_hid_profile);
        if(app->bt_held) { bt_profile_restore_default(app->bt_held); furi_record_close(RECORD_BT); }
    }
    if(furi_hal_bt_extra_beacon_is_active()) furi_hal_bt_extra_beacon_stop();
    furi_hal_serial_deinit(app->serial_handle);
    furi_hal_serial_control_release(app->serial_handle);
    furi_stream_buffer_free(app->rx_stream);
    furi_mutex_free(app->data_mutex); furi_mutex_free(app->tx_mutex);
    expansion_enable(app->expansion); furi_record_close(RECORD_EXPANSION);
    view_dispatcher_remove_view(app->view_dispatcher, 0); view_dispatcher_remove_view(app->view_dispatcher, 1);
    submenu_free(app->menu); text_box_free(app->text_box); view_dispatcher_free(app->view_dispatcher);
    furi_record_close(RECORD_GUI); furi_record_close(RECORD_STORAGE);
    free(app); return 0;
}
