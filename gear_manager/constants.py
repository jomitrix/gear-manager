"""Constants, Vendor IDs, and Product IDs for Gear Manager."""

# Vendor IDs
LOGITECH_VID = 0x046D
RAZER_VID = 0x1532

# Logitech G515 Product IDs
G515_WIRED_PID = 0xC355
G515_WIRELESS_PID = 0x40B4
G515_RECEIVER_PID = 0xC547

# Razer DeathAdder V3 HyperSpeed Product IDs
DEATHADDER_V3_HS_WIRED_PID = 0x00C4
DEATHADDER_V3_HS_WIRELESS_PID = 0x00C5

# Razer BlackShark V2 HyperSpeed / Pro Product IDs
BLACKSHARK_V2_HS_DONGLE_PID = 0x0565
BLACKSHARK_V2_HS_WIRED_PID = 0x0566
BLACKSHARK_V2_PRO_2023_PID = 0x0555

# HID++ Report IDs
REPORT_SHORT = 0x10
REPORT_LONG = 0x11

# HID++ Features
FEATURE_ROOT = 0x0000
FEATURE_FEATURE_SET = 0x0001
FEATURE_DEVICE_FW_VERSION = 0x0003
FEATURE_DEVICE_NAME = 0x0005
FEATURE_BATTERY_STATUS = 0x1000
FEATURE_UNIFIED_BATTERY = 0x1004
FEATURE_RGB_EFFECTS = 0x8071
FEATURE_PROFILE_MANAGEMENT = 0x8101
FEATURE_ONBOARD_PROFILES = 0x8100

# RGB Effects for G515 Feature 0x8071 (Cluster 0)
EFFECT_OFF = 0x00
EFFECT_STATIC = 0x01
EFFECT_BREATHE = 0x02
EFFECT_CYCLE = 0x03
EFFECT_WAVE = 0x04
EFFECT_RIPPLE = 0x05

# Legacy constants for compatibility
EFFECT_DISABLED = 0x00
EFFECT_PULSE = 0x02
EFFECT_CYCLE_LEGACY = 0x03
EFFECT_WAVE_LEGACY = 0x04

WAVE_DIRECTIONS = {
    "Da Sinistra a Destra": 1,
    "Da Destra a Sinistra": 6,
    "Dal Centro all'Esterno": 3,
    "Dall'Esterno al Centro": 8,
    "Dall'Alto al Basso": 2,
    "Dal Basso all'Alto": 7,
    # English aliases
    "left-to-right": 1,
    "right-to-left": 6,
    "center-out": 3,
    "center-in": 8,
    "down": 2,
    "up": 7,
    "right": 1,
    "left": 6,
}

COLOR_PRESETS = {
    "Cyan (Logitech)": "#00B8FC",
    "Razer Green": "#00FF00",
    "Magenta": "#FF00AB",
    "Neon Blue": "#0066FF",
    "Ice Blue": "#80AAFF",
    "Emerald": "#00E676",
    "Crimson Red": "#FF1744",
    "Amber Orange": "#FF6D00",
    "Golden Yellow": "#FFD600",
    "Deep Purple": "#7C4DFF",
    "Warm White": "#FFE8D0",
    "Pure White": "#FFFFFF",
}

# Software claim control parameters
SW_ACTIVE_PAYLOAD = bytes([0x01, 0x03, 0x04])
SW_RELEASE_PAYLOAD = bytes([0x01, 0x00, 0x00])
PM_DISABLE_PAYLOAD = bytes([0x05])
OP_DISABLE_PAYLOAD = bytes([0x02])

