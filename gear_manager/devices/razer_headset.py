"""Razer BlackShark V2 HyperSpeed headset driver for Gear Manager."""

import glob
import logging
import os
import select
import subprocess
import time
from typing import Any, Dict, List, Optional, Tuple

from ..constants import (
    BLACKSHARK_V2_HS_DONGLE_PID,
    BLACKSHARK_V2_HS_WIRED_PID,
    BLACKSHARK_V2_PRO_2023_PID,
    RAZER_VID,
)
from ..models import BaseDevice, BatteryInfo, DeviceType

logger = logging.getLogger("gear.razer_headset")

# Razer MediaTek 2.4G Vendor Protocol constants
REPORT_ID = 0x02
FRAME_LEN = 63  # 64 bytes total with report ID prefix

CMD_BATTERY = 0x21
CMD_CHARGING = 0x2A

VENDOR_PAGE = bytes([0x06, 0x14, 0xFF])


def _build_frame(seq: int, cmd: int, domain: int = 0x80) -> bytes:
    """Build a 64-byte vendor HID report for BlackShark V2 HyperSpeed.

    domain 0x80: 2.4 GHz dongle (1532:0565)
    domain 0x00: USB-C cable (1532:056E)
    """
    p = bytearray(FRAME_LEN)
    p[1] = seq
    p[5] = 0x04  # Query payload length
    p[8] = domain
    p[9] = cmd
    # XOR checksum seeded with REPORT_ID (0x02)
    chk = REPORT_ID
    for b in p[:61]:
        chk ^= b
    p[61] = chk
    return bytes([REPORT_ID]) + bytes(p)


class RazerBlackSharkDevice(BaseDevice):
    """Driver for Razer BlackShark V2 HyperSpeed wireless headset."""

    device_id = "razer_blackshark"
    name = "Razer BlackShark V2 HyperSpeed"
    device_type = DeviceType.HEADSET
    icon = "🎧"

    SUPPORTED_PIDS = {
        BLACKSHARK_V2_HS_DONGLE_PID,
        BLACKSHARK_V2_HS_WIRED_PID,
        BLACKSHARK_V2_PRO_2023_PID,
        0x056E,  # BlackShark V2 HS USB-C Cable
    }

    def __init__(self):
        self.node: Optional[str] = None
        self.pid: int = BLACKSHARK_V2_HS_DONGLE_PID
        self._domain: int = 0x80
        self._seq: int = 0
        self.fd: Optional[int] = None
        self._openrazer_dev = None
        self._last_known_battery: Optional[int] = None
        self._battery_cache = BatteryInfo(status="Non collegato", supported=True)
        self.has_permission = True
        self._volume: Optional[int] = None
        self._mic_muted = False
        self._last_poll = 0.0
        self.refresh()

    def refresh(self) -> None:
        """Scan system for BlackShark dongle via OpenRazer or direct vendor protocol."""
        now = time.time()
        if now - self._last_poll < 1.5 and (self.node is not None or self._openrazer_dev is not None):
            return
        self._last_poll = now

        # 1. Try OpenRazer D-Bus Client
        self._openrazer_dev = None
        try:
            import openrazer.client

            mgr = openrazer.client.DeviceManager()
            for dev in mgr.devices:
                name_l = dev.name.lower()
                dev_type = getattr(dev, "type", "").lower()
                if "blackshark" in name_l or "headset" in dev_type or "audio" in dev_type or "headphone" in name_l:
                    self._openrazer_dev = dev
                    break
        except Exception as e:
            logger.debug("OpenRazer daemon headset check failed: %s", e)

        if self._openrazer_dev and hasattr(self._openrazer_dev, "battery_level"):
            try:
                lvl = int(self._openrazer_dev.battery_level)
                is_chg = bool(getattr(self._openrazer_dev, "is_charging", False))
                if lvl >= 0:
                    self._last_known_battery = lvl
                    self._battery_cache = BatteryInfo(
                        percentage=lvl,
                        is_charging=is_chg,
                        status="In carica" if is_chg else "In uso",
                        supported=True,
                    )
                    self.has_permission = True
                    self._refresh_audio_status()
                    return
            except Exception as e:
                logger.debug("OpenRazer battery read failed on headset: %s", e)

        # 2. Try sysfs driver if razerheadset is loaded
        for p in glob.glob("/sys/bus/hid/drivers/razer*/*1532:056*"):
            charge_file = os.path.join(p, "charge_level")
            if os.path.exists(charge_file):
                try:
                    with open(charge_file, "r") as f:
                        raw = int(f.read().strip())
                    is_chg = False
                    status_file = os.path.join(p, "charge_status")
                    if os.path.exists(status_file):
                        with open(status_file, "r") as sf:
                            is_chg = int(sf.read().strip()) != 0
                    pct = int(round(raw / 255.0 * 100)) if raw > 100 else raw
                    self._last_known_battery = pct
                    self._battery_cache = BatteryInfo(
                        percentage=pct,
                        is_charging=is_chg,
                        status="In carica" if is_chg else "In uso",
                        supported=True,
                    )
                    self.has_permission = True
                    self._refresh_audio_status()
                    return
                except Exception as e:
                    logger.debug("sysfs headset battery read failed: %s", e)

        # 3. Direct Razer MediaTek vendor protocol on /dev/hidraw*
        node = self._find_node()
        if not node:
            self.node = None
            self._battery_cache = BatteryInfo(
                percentage=self._last_known_battery,
                status="Non collegato",
                supported=True,
            )
            self._refresh_audio_status()
            return

        self.node = node

        if not os.access(node, os.R_OK | os.W_OK):
            self.has_permission = False
            self._battery_cache = BatteryInfo(
                percentage=self._last_known_battery,
                status="Permessi udev necessari",
                supported=True,
            )
            self._refresh_audio_status()
            return

        self.has_permission = True
        self._read_battery_dongle()
        self._refresh_audio_status()

    @property
    def is_connected(self) -> bool:
        return (self._openrazer_dev is not None) or (self.node is not None)

    @property
    def is_online(self) -> bool:
        if not self.is_connected:
            return False
        return self._battery_cache.status in ("In uso", "In carica") or self._battery_cache.percentage is not None

    @property
    def connection_info(self) -> str:
        if not self.is_connected:
            return "Disconnesso"
        if self.pid == 0x056E or self._domain == 0x00:
            return "Cavo USB Type-C"
        return "Razer HyperSpeed Wireless 2.4G"

    def get_battery(self) -> BatteryInfo:
        return self._battery_cache

    def get_audio_info(self) -> Dict[str, Any]:
        """Return volume percentage and microphone status."""
        return {
            "volume": self._volume,
            "mic_muted": self._mic_muted,
        }

    def _find_node(self) -> Optional[str]:
        for path in sorted(glob.glob("/sys/class/hidraw/hidraw*")):
            dev_name = os.path.basename(path)
            node = f"/dev/{dev_name}"
            uevent_path = os.path.join(path, "device", "uevent")
            desc_path = os.path.join(path, "device", "report_descriptor")

            if not os.path.exists(uevent_path):
                continue
            try:
                with open(uevent_path, "r", encoding="utf-8", errors="ignore") as f:
                    u = dict(line.strip().split("=", 1) for line in f if "=" in line)
            except Exception:
                continue

            hid_id = u.get("HID_ID", "")
            parts = hid_id.split(":")
            if len(parts) < 3:
                continue
            try:
                vid = int(parts[1], 16)
                pid = int(parts[2], 16)
            except ValueError:
                continue

            if vid == RAZER_VID and (pid in self.SUPPORTED_PIDS or "blackshark" in u.get("HID_NAME", "").lower()):
                self.pid = pid
                self._domain = 0x00 if pid == 0x056E else 0x80
                # Check for Usage Page 0xFF14 and Report ID 0x02
                if os.path.exists(desc_path):
                    try:
                        with open(desc_path, "rb") as f:
                            desc = f.read()
                        if VENDOR_PAGE in desc and b"\x85\x02" in desc:
                            return node
                    except Exception:
                        pass
                return node
        return None

    def _query_dongle(self, fd: int, cmd: int) -> Optional[int]:
        """Send a GET command with XOR checksum and return the payload byte."""
        seq = 0x60 | (self._seq & 0x1F)
        self._seq = (self._seq + 1) & 0xFF
        frame_bytes = _build_frame(seq, cmd, self._domain)
        try:
            os.write(fd, frame_bytes)
        except Exception:
            return None

        deadline = time.time() + 0.35
        while time.time() < deadline:
            remaining = max(0.01, deadline - time.time())
            r, _, _ = select.select([fd], [], [], remaining)
            if not r:
                break
            try:
                data = os.read(fd, 64)
            except Exception:
                break
            if not data:
                continue
            d = data[1:] if data[0] == REPORT_ID else data
            # Response: [1] seq, [9] cmd, [10] ack=0x01, [11] count, [12..] payload
            if len(d) >= 13 and d[1] == seq and d[9] == cmd and d[10] == 0x01:
                return d[12]
        return None

    def _read_battery_dongle(self) -> None:
        """Query battery level using the Razer MediaTek vendor protocol."""
        if not self.node or not os.access(self.node, os.R_OK | os.W_OK):
            return

        try:
            fd = os.open(self.node, os.O_RDWR | os.O_NONBLOCK)
        except Exception as e:
            logger.debug("Cannot open %s: %s", self.node, e)
            self._battery_cache = BatteryInfo(
                percentage=self._last_known_battery,
                status="Non accessibile",
                supported=True,
            )
            return

        try:
            # Drain stale buffer
            while True:
                r, _, _ = select.select([fd], [], [], 0.0)
                if r:
                    try:
                        os.read(fd, 64)
                    except Exception:
                        break
                else:
                    break

            bat_val = self._query_dongle(fd, CMD_BATTERY)
            if bat_val is None or bat_val > 100:
                # Headset is in standby or switched off
                status_str = "Standby" if self._last_known_battery is not None else "Standby / Spento"
                self._battery_cache = BatteryInfo(
                    percentage=self._last_known_battery,
                    is_charging=False,
                    status=status_str,
                    supported=True,
                )
                return

            chg_val = self._query_dongle(fd, CMD_CHARGING)
            is_charging = bool(chg_val and chg_val > 0)
            self._last_known_battery = bat_val
            status = "In carica" if is_charging else "In uso"
            self._battery_cache = BatteryInfo(
                percentage=bat_val,
                is_charging=is_charging,
                status=status,
                supported=True,
            )
        except Exception as e:
            logger.debug("BlackShark battery query error: %s", e)
            self._battery_cache = BatteryInfo(
                percentage=self._last_known_battery,
                status="Standby / Inattivo",
                supported=True,
            )
        finally:
            try:
                os.close(fd)
            except Exception:
                pass

    def _refresh_audio_status(self) -> None:
        """Query wpctl / WirePlumber for BlackShark sink volume and mic state."""
        try:
            res = subprocess.run(["wpctl", "status"], capture_output=True, text=True, timeout=1.0)
            if res.returncode == 0:
                lines = res.stdout.splitlines()
                for line in lines:
                    if "BlackShark" in line and "[vol:" in line:
                        part = line.split("[vol:")[1].split("]")[0].strip()
                        try:
                            self._volume = int(round(float(part.split()[0]) * 100))
                        except Exception:
                            pass
                        if "MUTED" in line:
                            self._mic_muted = True
                        break
        except Exception:
            pass

    def get_capabilities(self) -> Dict[str, Any]:
        return {
            "battery": True,
            "rgb": False,
            "audio_monitoring": True,
        }
