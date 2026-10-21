"""Configuration storage for Gear Manager."""

import json
import os
from typing import Any, Dict

CONFIG_DIR = os.path.expanduser("~/.config/gear-manager")
CONFIG_FILE = os.path.join(CONFIG_DIR, "config.json")

AUTOSTART_DIR = os.path.expanduser("~/.config/autostart")
AUTOSTART_FILE = os.path.join(AUTOSTART_DIR, "gear-manager.desktop")

AUTOSTART_DESKTOP_CONTENT = """[Desktop Entry]
Type=Application
Name=Gear Manager
GenericName=Unified Desk Setup Manager
Comment=Gestione unificata periferiche (Logitech G515, Razer DeathAdder V3, Razer BlackShark V2)
Exec=gear-daemon
Icon=gear-manager
Terminal=false
Categories=Utility;Settings;HardwareSettings;
X-GNOME-Autostart-enabled=true
"""

# Migration support from legacy g515-manager config
LEGACY_CONFIG_FILE = os.path.expanduser("~/.config/g515-manager/config.json")

DEFAULT_CONFIG: Dict[str, Any] = {
    "managed_devices": [
        "logitech_g515",
        "razer_deathadder",
        "razer_blackshark",
    ],
    "g515": {
        "effect": "static",
        "color": "#00B8FC",
        "brightness": 100,
        "speed": 5,
        "direction": "Da Sinistra a Destra",
    },
    "deathadder": {
        "dpi": 800,
        "poll_rate": 1000,
    },
    "general": {
        "poll_interval_sec": 3,
        "autostart": True,
        "start_in_tray": False,
        "show_battery_in_tray_text": True,
    },
}


def is_autostart_enabled() -> bool:
    """Check if gear-manager is configured to run at session startup."""
    return os.path.exists(AUTOSTART_FILE)


def set_autostart_enabled(enabled: bool) -> bool:
    """Enable or disable native autostart via ~/.config/autostart."""
    try:
        if enabled:
            os.makedirs(AUTOSTART_DIR, exist_ok=True)
            with open(AUTOSTART_FILE, "w", encoding="utf-8") as f:
                f.write(AUTOSTART_DESKTOP_CONTENT)
        else:
            if os.path.exists(AUTOSTART_FILE):
                os.remove(AUTOSTART_FILE)
        return True
    except Exception:
        return False


def load_config() -> Dict[str, Any]:
    """Load config from disk with legacy migration support."""
    config = DEFAULT_CONFIG.copy()

    # Check new config file
    if os.path.exists(CONFIG_FILE):
        try:
            with open(CONFIG_FILE, "r", encoding="utf-8") as f:
                data = json.load(f)
            config.update(data)
            return config
        except Exception:
            pass

    # Attempt migration from legacy g515-manager
    if os.path.exists(LEGACY_CONFIG_FILE):
        try:
            with open(LEGACY_CONFIG_FILE, "r", encoding="utf-8") as f:
                legacy = json.load(f)
            if "effect" in legacy:
                config["g515"]["effect"] = legacy.get("effect", "static")
            if "color" in legacy:
                config["g515"]["color"] = legacy.get("color", "#00B8FC")
            if "brightness" in legacy:
                config["g515"]["brightness"] = legacy.get("brightness", 100)
            if "speed" in legacy:
                config["g515"]["speed"] = legacy.get("speed", 5)
            save_config(config)
            return config
        except Exception:
            pass

    return config


def notify_daemon_reload():
    """Notify running gear-daemon via IPC Unix domain socket to reload config."""
    runtime_dir = os.environ.get("XDG_RUNTIME_DIR")
    sock_path = os.path.join(runtime_dir, "gear-manager.sock") if runtime_dir else f"/tmp/gear-manager-{os.getuid()}.sock"
    if os.path.exists(sock_path):
        import socket
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
                s.settimeout(0.5)
                s.connect(sock_path)
                s.sendall(b'{"cmd":"reload_config"}\n')
                s.recv(512)
        except Exception:
            pass


def save_config(config: Dict[str, Any]) -> bool:
    """Save config to disk and notify daemon."""
    try:
        os.makedirs(CONFIG_DIR, exist_ok=True)
        with open(CONFIG_FILE, "w", encoding="utf-8") as f:
            json.dump(config, f, indent=2)
        notify_daemon_reload()
        return True
    except Exception:
        return False
