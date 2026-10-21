"""Logitech G515 TKL Lightspeed keyboard driver for Gear Manager."""

import glob
import logging
import os
import select
import struct
import time
from typing import Any, Dict, List, Optional, Tuple

from ..constants import (
    COLOR_PRESETS,
    EFFECT_BREATHE,
    EFFECT_CYCLE,
    EFFECT_CYCLE_LEGACY,
    EFFECT_PULSE,
    EFFECT_STATIC,
    EFFECT_WAVE,
    EFFECT_WAVE_LEGACY,
    FEATURE_BATTERY_STATUS,
    FEATURE_DEVICE_NAME,
    FEATURE_ONBOARD_PROFILES,
    FEATURE_PROFILE_MANAGEMENT,
    FEATURE_RGB_EFFECTS,
    FEATURE_ROOT,
    FEATURE_UNIFIED_BATTERY,
    G515_RECEIVER_PID,
    G515_WIRED_PID,
    G515_WIRELESS_PID,
    LOGITECH_VID,
    PM_DISABLE_PAYLOAD,
    REPORT_LONG,
    REPORT_SHORT,
    SW_ACTIVE_PAYLOAD,
    SW_RELEASE_PAYLOAD,
    WAVE_DIRECTIONS,
)
from ..models import BaseDevice, BatteryInfo, DeviceType

logger = logging.getLogger("gear.logitech_g515")


def hex_to_rgb(hex_code: str) -> Tuple[int, int, int]:
    hex_code = hex_code.strip().lstrip("#")
    if len(hex_code) == 3:
        hex_code = "".join(c * 2 for c in hex_code)
    if len(hex_code) != 6:
        raise ValueError(f"Invalid hex color: {hex_code}")
    return int(hex_code[0:2], 16), int(hex_code[2:4], 16), int(hex_code[4:6], 16)


def rgb_to_hex(r: int, g: int, b: int) -> str:
    return f"#{r:02X}{g:02X}{b:02X}"


class LogitechG515Device(BaseDevice):
    """Driver for Logitech G515 TKL Lightspeed."""

    device_id = "logitech_g515"
    name = "Logitech G515 TKL Lightspeed"
    device_type = DeviceType.KEYBOARD
    icon = "⌨️"

    def __init__(self):
        self.node: Optional[str] = None
        self.pid: int = G515_WIRED_PID
        self.fd: Optional[int] = None
        self.dev_idx: int = 0xFF
        self._sw_id = 1
        self.features: Dict[int, int] = {}
        self._last_known_battery: Optional[int] = None
        self._battery_cache = BatteryInfo(status="Non rilevato", supported=True)
        self._last_poll = 0.0
        self._is_online = False
        self.just_came_online = False
        self.has_permission = True
        self.refresh()

    def _check_sysfs_online(self) -> Optional[bool]:
        """Check if kernel driver marks the wireless device as online."""
        for p in glob.glob("/sys/class/power_supply/hidpp_battery_*/uevent"):
            try:
                with open(p, "r") as f:
                    u = dict(line.strip().split("=", 1) for line in f if "=" in line)
                model = u.get("POWER_SUPPLY_MODEL_NAME", "")
                if "G515" in model or "046D:40B4" in p.upper() or "046D:C355" in p.upper():
                    online = u.get("POWER_SUPPLY_ONLINE")
                    if online is not None:
                        return online == "1"
            except Exception:
                pass
        return None

    def _quick_ping(self) -> bool:
        """Fast ping to check whether keyboard is actively communicating right now."""
        if not self.node or not os.path.exists(self.node):
            return False
        fd = None
        try:
            fd = os.open(self.node, os.O_RDWR | os.O_NONBLOCK)
            target_idx = self.dev_idx if self.dev_idx in (0x01, 0xFF) else 0xFF
            packet = struct.pack("!BBBB", REPORT_LONG, target_idx, FEATURE_ROOT, 0x01)
            packet += bytes([0x00, 0x01]) + b"\x00" * 14
            os.write(fd, packet)

            r, _, _ = select.select([fd], [], [], 0.08)
            if not r:
                return False

            resp = os.read(fd, 64)
            if resp and len(resp) >= 4 and resp[0] in (REPORT_SHORT, REPORT_LONG):
                if resp[2] == FEATURE_ROOT:
                    return True
            return False
        except Exception:
            return False
        finally:
            if fd is not None:
                try:
                    os.close(fd)
                except Exception:
                    pass

    def refresh(self) -> None:
        """Scan system for G515 nodes and update status."""
        now = time.time()
        # Avoid excessively fast re-probing within 1.0 second
        if now - self._last_poll < 1.0 and self.node is not None:
            return
        self._last_poll = now

        candidates = self._find_nodes()
        if not candidates:
            self.node = None
            if self._is_online:
                self._is_online = False
                logger.info("Logitech G515 disconnessa / spenta.")
            self._battery_cache = BatteryInfo(
                percentage=self._last_known_battery,
                status="Disconnessa",
                supported=True,
            )
            return

        # Check permissions
        accessible = [c for c in candidates if c["accessible"] and c["has_hidpp"]]
        if not accessible:
            self.has_permission = False
            self.node = candidates[0]["node"]
            self._is_online = False
            self._battery_cache = BatteryInfo(
                percentage=self._last_known_battery,
                status="Permessi udev necessari",
                supported=True,
            )
            return

        self.has_permission = True
        cand = accessible[0]
        self.node = cand["node"]
        self.pid = cand["pid"]

        # Check if keyboard is actively communicating
        was_online = self._is_online
        sysfs_online = self._check_sysfs_online()
        if sysfs_online is False:
            is_now_online = False
        else:
            is_now_online = self._quick_ping()

        self._is_online = is_now_online

        if not was_online and is_now_online:
            logger.info("Logitech G515 tornata ONLINE da standby/spento! (was=%s, now=%s)", was_online, is_now_online)
            self.just_came_online = True
        elif was_online and not is_now_online:
            logger.info("Logitech G515 passata in STANDBY / spenta.")

        # Read battery
        bat = self._query_battery()
        if bat.percentage is not None:
            status_str = bat.status
            if not self._is_online and not bat.is_charging:
                status_str = "Standby"
            self._battery_cache = BatteryInfo(
                percentage=bat.percentage,
                is_charging=bat.is_charging,
                status=status_str,
                supported=True,
            )
        else:
            status_str = "In uso" if self._is_online else "Standby"
            self._battery_cache = BatteryInfo(
                percentage=self._last_known_battery,
                status=status_str,
                supported=True,
            )

    @property
    def is_connected(self) -> bool:
        return self.node is not None

    @property
    def is_online(self) -> bool:
        return self._is_online

    @property
    def connection_info(self) -> str:
        if not self.is_connected:
            return "Disconnessa"
        if self.pid == G515_WIRED_PID:
            return "Cavo USB"
        return "Lightspeed Wireless 2.4G"

    def get_battery(self) -> BatteryInfo:
        return self._battery_cache

    def get_capabilities(self) -> Dict[str, Any]:
        return {
            "rgb": True,
            "brightness": True,
            "battery": True,
            "effects": ["static", "breathe", "cycle", "wave", "off"],
        }

    # --- HID++ Low-Level Operations ---

    def _find_nodes(self) -> List[Dict[str, Any]]:
        results = []
        for path in sorted(glob.glob("/sys/class/hidraw/hidraw*")):
            dev_name = os.path.basename(path)
            node = f"/dev/{dev_name}"
            uevent_path = os.path.join(path, "device", "uevent")
            desc_path = os.path.join(path, "device", "report_descriptor")

            if not os.path.exists(uevent_path):
                continue

            try:
                with open(uevent_path, "r", encoding="utf-8", errors="ignore") as f:
                    uevent = dict(line.strip().split("=", 1) for line in f if "=" in line)
            except Exception:
                continue

            hid_id = uevent.get("HID_ID", "")
            parts = hid_id.split(":")
            if len(parts) < 3:
                continue

            try:
                vid = int(parts[1], 16)
                pid = int(parts[2], 16)
            except ValueError:
                continue

            if vid != LOGITECH_VID:
                continue

            has_hidpp = False
            if os.path.exists(desc_path):
                try:
                    with open(desc_path, "rb") as f:
                        desc = f.read()
                    if b"\x06\x00\xff" in desc and b"\x85\x11" in desc:
                        has_hidpp = True
                except Exception:
                    pass

            if pid in (G515_WIRED_PID, G515_WIRELESS_PID, G515_RECEIVER_PID):
                results.append(
                    {
                        "node": node,
                        "pid": pid,
                        "has_hidpp": has_hidpp,
                        "accessible": os.access(node, os.R_OK | os.W_OK),
                    }
                )

        # Prioritize accessible direct nodes (40B4 / C355) over generic receiver (C547)
        def score(d):
            s = 0
            if d["accessible"]:
                s += 100
            if d["has_hidpp"]:
                s += 50
            if d["pid"] != G515_RECEIVER_PID:
                s += 20
            return s

        results.sort(key=score, reverse=True)
        return results

    def _open_session(self) -> bool:
        if not self.node or not os.path.exists(self.node):
            nodes = self._find_device_nodes()
            if nodes:
                self.node = nodes[0]["node"]
                self.pid = nodes[0]["pid"]
            else:
                return False

        if self.fd is not None:
            try:
                # Test whether descriptor is still responsive
                select.select([self.fd], [], [], 0.0)
            except Exception:
                self._close_session()

        if self.fd is None:
            try:
                self.fd = os.open(self.node, os.O_RDWR | os.O_NONBLOCK)
            except Exception as e:
                logger.debug("Failed to open %s: %s", self.node, e)
                return False

        candidates = [0xFF, 0x01] if self.pid != G515_RECEIVER_PID else [0x01, 0xFF]

        for attempt in range(3):
            for idx in candidates:
                self.dev_idx = idx
                try:
                    res = self._feature_request(FEATURE_ROOT, 0x00, bytes([0x00, 0x01]), timeout_s=0.45)
                    if res is not None:
                        return True
                except Exception:
                    pass
            if attempt < 2:
                time.sleep(0.06)

        self._close_session()
        return False

    def _close_session(self) -> None:
        if self.fd is not None:
            try:
                os.close(self.fd)
            except Exception:
                pass
            self.fd = None

    def _next_sw_id(self) -> int:
        self._sw_id = (self._sw_id % 14) + 1
        return self._sw_id

    def _feature_request(
        self,
        feat_idx: int,
        func_idx: int,
        params: bytes = b"",
        timeout_s: float = 0.5,
    ) -> Optional[bytes]:
        if self.fd is None:
            return None

        try:
            sw_id = self._next_sw_id()
            func_sw = ((func_idx & 0x0F) << 4) | (sw_id & 0x0F)
            packet = struct.pack("!BBBB", REPORT_LONG, self.dev_idx, feat_idx, func_sw)
            packet += (params or b"").ljust(16, b"\x00")[:16]

            # Flush stale incoming packets
            while True:
                r, _, _ = select.select([self.fd], [], [], 0.0)
                if r:
                    try:
                        os.read(self.fd, 64)
                    except Exception:
                        break
                else:
                    break

            try:
                os.write(self.fd, packet)
            except Exception:
                return None

            deadline = time.time() + timeout_s
            while time.time() < deadline:
                remaining = max(0.01, deadline - time.time())
                r, _, _ = select.select([self.fd], [], [], remaining)
                if not r:
                    break
                try:
                    resp = os.read(self.fd, 64)
                except Exception:
                    break

                if not resp or len(resp) < 4:
                    continue

                if resp[0] not in (REPORT_SHORT, REPORT_LONG):
                    continue

                resp_feat = resp[2]
                resp_func_sw = resp[3]

                if resp_feat == 0xFF and len(resp) > 4 and resp[4] == feat_idx:
                    return None

                if resp_feat == feat_idx and ((resp_func_sw >> 4) & 0x0F) == func_idx:
                    return resp[4:]

            return None
        except Exception as e:
            logger.debug("Exception in _feature_request: %s", e)
            return None

    def _get_feature_index(self, feat_id: int) -> Optional[int]:
        if feat_id in self.features:
            return self.features[feat_id]
        p = struct.pack("!H", feat_id)
        reply = self._feature_request(FEATURE_ROOT, 0x00, p, timeout_s=0.3)
        if reply and len(reply) >= 1 and reply[0] > 0:
            self.features[feat_id] = reply[0]
            return reply[0]
        return None

    def _query_battery(self) -> BatteryInfo:
        # 1. Linux kernel power_supply sysfs (hidpp_battery_*)
        # This is instantly available, maintained by kernel driver, and never causes radio wake stalls.
        for p in glob.glob("/sys/class/power_supply/hidpp_battery_*/uevent"):
            try:
                with open(p, "r") as f:
                    u = dict(line.strip().split("=", 1) for line in f if "=" in line)
                model = u.get("POWER_SUPPLY_MODEL_NAME", "")
                if "G515" in model or "046D:40B4" in p.upper() or "046D:C355" in p.upper():
                    cap = int(u.get("POWER_SUPPLY_CAPACITY", 100))
                    stat = u.get("POWER_SUPPLY_STATUS", "Discharging")
                    is_chg = stat.lower() == "charging"
                    self._last_known_battery = cap
                    return BatteryInfo(
                        percentage=cap,
                        is_charging=is_chg,
                        status="In carica" if is_chg else "In uso",
                        supported=True,
                    )
            except Exception:
                pass

        # 2. Check Unified Battery (0x1004) - Function 1 (getBatteryUnified)
        feat_ub = self._get_feature_index(FEATURE_UNIFIED_BATTERY)
        if feat_ub:
            rep = self._feature_request(feat_ub, 0x01, b"", timeout_s=0.35)
            if rep and len(rep) >= 3:
                pct = rep[0]
                status_byte = rep[2]
                status_map = {
                    0: "In uso",
                    1: "In carica",
                    2: "Quasi carica",
                    3: "Carica completa",
                    4: "Ricarica lenta",
                }
                if pct > 0 and pct <= 100:
                    self._last_known_battery = pct
                    return BatteryInfo(
                        percentage=pct,
                        is_charging=status_byte in (1, 4),
                        status=status_map.get(status_byte, "In uso"),
                        supported=True,
                    )

        # 3. Check Battery Status (0x1000)
        feat_bs = self._get_feature_index(FEATURE_BATTERY_STATUS)
        if feat_bs:
            rep = self._feature_request(feat_bs, 0x00, b"", timeout_s=0.3)
            if rep and len(rep) >= 1 and 0 < rep[0] <= 100:
                self._last_known_battery = rep[0]
                return BatteryInfo(
                    percentage=rep[0],
                    is_charging=False,
                    status="In uso",
                    supported=True,
                )

        if self.pid == G515_WIRED_PID:
            return BatteryInfo(percentage=100, is_charging=False, status="Alimentata via cavo", supported=False)

        # Retain last known battery percentage if sleeping / standby
        if self._last_known_battery is not None:
            return BatteryInfo(
                percentage=self._last_known_battery,
                is_charging=False,
                status="Standby",
                supported=True,
            )

        return BatteryInfo(percentage=None, status="Inattiva", supported=True)

    # --- Lighting Controls ---

    def _claim_software_control(self) -> None:
        pm_idx = self._get_feature_index(FEATURE_PROFILE_MANAGEMENT)
        if pm_idx:
            try:
                self._feature_request(pm_idx, 0x06, PM_DISABLE_PAYLOAD, timeout_s=0.3)
            except Exception:
                pass

        op_idx = self._get_feature_index(FEATURE_ONBOARD_PROFILES)
        if op_idx:
            try:
                self._feature_request(op_idx, 0x01, bytes([0x02]), timeout_s=0.3)
            except Exception:
                pass

        rgb_idx = self._get_feature_index(FEATURE_RGB_EFFECTS)
        if rgb_idx:
            try:
                self._feature_request(rgb_idx, 0x05, SW_ACTIVE_PAYLOAD, timeout_s=0.3)
            except Exception:
                pass

    def apply_effect(
        self,
        effect: str,
        color_hex: str = "#00B8FC",
        brightness: int = 100,
        speed: int = 5,
        direction: str = "Da Sinistra a Destra",
    ) -> bool:
        """Apply RGB lighting configuration."""
        try:
            if not self._open_session():
                logger.warning("apply_effect: Impossibile stabilire sessione con G515.")
                return False

            self._claim_software_control()
            rgb_idx = self._get_feature_index(FEATURE_RGB_EFFECTS)
            if not rgb_idx:
                logger.warning("apply_effect: Feature RGB Effects (0x8071) non disponibile.")
                return False

            effect = (effect or "static").lower().strip()
            try:
                r, g, b = hex_to_rgb(color_hex)
            except Exception:
                r, g, b = (0, 184, 252)

            b_val = max(1, min(100, brightness))
            speed = max(1, min(10, speed))

            # Feature 0x8071 Cluster 0 effect indices:
            # 0: Off, 1: Static, 2: Breathe (0x0A), 3: Cycle (0x15), 4: Wave (0x16)
            if effect in ("off", "disabled", "black", "spento") or brightness == 0:
                effect_idx = 0x00
                params = b"\x00" * 10
            elif effect in ("static", "color", "solid", "statico"):
                effect_idx = 0x01
                b_mult = b_val / 100.0
                r_eff = int(round(r * b_mult))
                g_eff = int(round(g * b_mult))
                b_eff = int(round(b * b_mult))
                # Static format: [R, G, B, 0x02, 0, 0, 0, 0, 0, 0]
                params = bytes([r_eff, g_eff, b_eff, 0x02]) + b"\x00" * 6
            elif effect in ("breathe", "pulse", "breathing", "respiro"):
                effect_idx = 0x02
                # Breathe format: [R, G, B, PeriodHi, PeriodLo, 0x00, Intensity, 0, 0, 0]
                # Period: speed 1=8000ms, speed 10=1700ms
                period_ms = int(8000 - (speed - 1) * (6300 / 9))
                params = bytearray(10)
                params[0] = r
                params[1] = g
                params[2] = b
                params[3] = (period_ms >> 8) & 0xFF
                params[4] = period_ms & 0xFF
                params[5] = 0x00
                params[6] = b_val
            elif effect in ("cycle", "rainbow", "ciclo", "ciclo colori", "spettro"):
                effect_idx = 0x03
                # Cycle format: [0x00, Saturation=0xFF, 0, 0, 0, 0, PeriodHi, PeriodLo, Intensity, 0x00]
                # Period: speed 1=12000ms, speed 10=2000ms
                period_ms = int(12000 - (speed - 1) * (10000 / 9))
                params = bytearray(10)
                params[1] = 0xFF
                params[6] = (period_ms >> 8) & 0xFF
                params[7] = period_ms & 0xFF
                params[8] = b_val
            elif effect in ("wave", "colorwave", "onda"):
                effect_idx = 0x04
                # Wave format: [0x00, Saturation=0xFF, 0, 0, 0, 0, PeriodHi, PeriodLo, Intensity, Direction]
                # Period: speed 1=6000ms, speed 10=1000ms
                period_ms = int(6000 - (speed - 1) * (5000 / 9))
                dir_val = WAVE_DIRECTIONS.get(direction, 1)
                params = bytearray(10)
                params[1] = 0xFF
                params[6] = (period_ms >> 8) & 0xFF
                params[7] = period_ms & 0xFF
                params[8] = b_val
                params[9] = dir_val
            else:
                return False

            # Payload: [Cluster 0, Effect Index, 10 bytes params, 0x01 (RAM apply)]
            payload = bytes([0x00, effect_idx]) + bytes(params) + bytes([0x01])
            res = self._feature_request(rgb_idx, 0x01, payload, timeout_s=0.6)
            return res is not None
        except Exception as e:
            logger.error("Eccezione durante apply_effect G515: %s", e)
            return False
        finally:
            self._close_session()
