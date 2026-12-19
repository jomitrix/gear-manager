"""Configuration helpers, systemd/XDG autostart, and pure IPC client for gear-daemon."""

import copy
import json
import os
import shutil
import socket
import subprocess
import time
from typing import Any, Dict, Optional

CONFIG_DIR = os.path.expanduser("~/.config/gear-manager")
CONFIG_FILE = os.path.join(CONFIG_DIR, "config.json")

AUTOSTART_DIR = os.path.expanduser("~/.config/autostart")
AUTOSTART_FILE = os.path.join(AUTOSTART_DIR, "gear-manager.desktop")

SYSTEMD_UNIT_NAME = "gear-daemon.service"
SYSTEMD_UNIT_PATHS = (
    os.path.expanduser("~/.config/systemd/user/gear-daemon.service"),
    "/usr/lib/systemd/user/gear-daemon.service",
    "/etc/systemd/user/gear-daemon.service",
)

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

DEFAULT_CONFIG: Dict[str, Any] = {
    "managed_devices": [
        "logitech_g515",
        "razer_deathadder",
        "razer_blackshark",
    ],
    "g515": {
        "effect": "static",
        "color": "#00B8FC",
        "reactive_color": "#FF8800",
        "reactive_duration_ms": 400,
        "reactive_fade_in_ms": 200,
        "reactive_fade_out_ms": 550,
        "brightness": 100,
        "reactive_brightness": 100,
        "speed": 5,
        "direction": "Da Sinistra a Destra",
    },
    "deathadder": {
        "dpi": 1000,
        "poll_rate": 1000,
    },
    "general": {
        "poll_interval_sec": 5,
        "autostart": True,
        "start_in_tray": False,
        "show_battery_in_tray_text": True,
        "low_battery_notify": True,
        "low_battery_threshold": 20,
    },
    "profiles": [],
    "active_profile": None,
}


def has_systemd_user_unit() -> bool:
    """Return True if systemd user service for gear-daemon is installed and systemctl is available."""
    if not shutil.which("systemctl"):
        return False
    return any(os.path.exists(p) for p in SYSTEMD_UNIT_PATHS)


def is_autostart_enabled() -> bool:
    """Check if gear-daemon is configured to start automatically (systemd --user or XDG autostart)."""
    if has_systemd_user_unit():
        try:
            res = subprocess.run(
                ["systemctl", "--user", "is-enabled", SYSTEMD_UNIT_NAME],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=1.5,
            )
            if res.returncode == 0:
                return True
        except Exception:
            pass
    return os.path.exists(AUTOSTART_FILE)


def set_autostart_enabled(enabled: bool) -> bool:
    """Enable or disable autostart via systemd --user (preferred) or ~/.config/autostart fallback."""
    if has_systemd_user_unit():
        try:
            action = "enable" if enabled else "disable"
            res = subprocess.run(
                ["systemctl", "--user", action, SYSTEMD_UNIT_NAME],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=3.0,
            )
            # Remove duplicate XDG autostart file when managed cleanly by systemd --user
            if os.path.exists(AUTOSTART_FILE):
                try:
                    os.remove(AUTOSTART_FILE)
                except OSError:
                    pass
            if res.returncode == 0:
                return True
        except Exception:
            pass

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
    """Load config from disk with deep-merge against defaults (fallback when daemon is offline)."""
    config = copy.deepcopy(DEFAULT_CONFIG)

    if os.path.exists(CONFIG_FILE):
        try:
            with open(CONFIG_FILE, "r", encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict):
                for key, val in data.items():
                    if isinstance(val, dict) and isinstance(config.get(key), dict):
                        config[key].update(val)
                    else:
                        config[key] = val
            return config
        except Exception:
            pass

    return config


def get_daemon_socket_path() -> str:
    runtime_dir = os.environ.get("XDG_RUNTIME_DIR")
    return (
        os.path.join(runtime_dir, "gear-manager.sock")
        if runtime_dir
        else f"/tmp/gear-manager-{os.getuid()}.sock"
    )


def is_daemon_running() -> bool:
    """Check if the ultra-lightweight Rust gear-daemon is alive."""
    sock_path = get_daemon_socket_path()
    if os.path.exists(sock_path):
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
                s.settimeout(0.3)
                s.connect(sock_path)
                return True
        except Exception:
            return False
    return False


def send_daemon_ipc(req: Dict[str, Any], timeout: float = 4.0) -> Optional[Dict[str, Any]]:
    """Send an IPC JSON command to the running gear-daemon and return its parsed response."""
    sock_path = get_daemon_socket_path()
    if not os.path.exists(sock_path):
        return None
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as s:
            s.settimeout(timeout)
            s.connect(sock_path)
            s.sendall((json.dumps(req) + "\n").encode("utf-8"))
            chunks = []
            while True:
                data = s.recv(8192)
                if not data:
                    break
                chunks.append(data)
                if b"\n" in data:
                    break
            raw = b"".join(chunks).decode("utf-8", errors="replace").strip()
            if raw:
                return json.loads(raw.splitlines()[0])
    except Exception:
        return None
    return None


def _find_daemon_command() -> Optional[list]:
    exe = shutil.which("gear-daemon") or shutil.which("gear-manager")
    if exe:
        return [exe] if os.path.basename(exe) == "gear-daemon" else [exe, "daemon"]

    # Local dev tree fallback (e.g. running python -m gear_manager.gui from repo)
    repo_root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    for rel in ("target/release/gear-manager", "target/debug/gear-manager"):
        cand = os.path.join(repo_root, rel)
        if os.path.isfile(cand) and os.access(cand, os.X_OK):
            return [cand, "daemon"]
    return None


def ensure_daemon_running(wait_sec: float = 3.0) -> bool:
    """Ensure gear-daemon is running (via systemd --user or detached spawn)."""
    if is_daemon_running():
        return True

    started = False
    if has_systemd_user_unit():
        try:
            res = subprocess.run(
                ["systemctl", "--user", "start", SYSTEMD_UNIT_NAME],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=2.5,
            )
            started = res.returncode == 0
        except Exception:
            started = False

    if not started:
        cmd = _find_daemon_command()
        if not cmd:
            return False
        try:
            subprocess.Popen(
                cmd,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                start_new_session=True,
            )
        except Exception:
            return False

    deadline = time.time() + wait_sec
    while time.time() < deadline:
        if is_daemon_running():
            return True
        time.sleep(0.1)
    return False
