"""Razer DeathAdder V3 HyperSpeed mouse driver for Gear Manager."""

import glob
import logging
import os
from typing import Any, Dict, List, Optional, Tuple

from ..models import BaseDevice, BatteryInfo, DeviceType

logger = logging.getLogger("gear.razer_mouse")


class RazerDeathAdderDevice(BaseDevice):
    """Driver for Razer DeathAdder V3 HyperSpeed via OpenRazer and sysfs."""

    device_id = "razer_deathadder"
    name = "Razer DeathAdder V3 HyperSpeed"
    device_type = DeviceType.MOUSE
    icon = "🖱️"

    def __init__(self):
        self._openrazer_dev = None
        self._sysfs_dir: Optional[str] = None
        self._last_known_battery: Optional[int] = None
        self._battery_cache = BatteryInfo(status="Non collegato", supported=True)
        self.refresh()

    def refresh(self) -> None:
        """Query OpenRazer daemon or sysfs for mouse state."""
        self._openrazer_dev = None
        self._sysfs_dir = None

        # 1. Try OpenRazer Python Client (D-Bus)
        try:
            import openrazer.client

            mgr = openrazer.client.DeviceManager()
            for dev in mgr.devices:
                name_l = dev.name.lower()
                if "deathadder" in name_l or "v3 hyperspeed" in name_l or dev.type == "mouse":
                    self._openrazer_dev = dev
                    break
        except Exception as e:
            logger.debug("OpenRazer daemon connection unavailable: %s", e)

        # 2. Try sysfs razermouse driver fallback
        paths = glob.glob("/sys/bus/hid/drivers/razermouse/*1532:00C*")
        if not paths:
            paths = glob.glob("/sys/bus/hid/drivers/razermouse/*")
        if paths:
            self._sysfs_dir = paths[0]

        # Read battery
        self._battery_cache = self._read_battery()

    @property
    def is_connected(self) -> bool:
        return (self._openrazer_dev is not None) or (self._sysfs_dir is not None)

    @property
    def is_online(self) -> bool:
        if not self.is_connected:
            return False
        # If battery is readable, device is online
        return self._battery_cache.percentage is not None

    @property
    def connection_info(self) -> str:
        if not self.is_connected:
            return "Disconnesso"
        if self._openrazer_dev:
            if "wireless" in self._openrazer_dev.name.lower():
                return "Razer HyperSpeed Wireless 2.4G"
            return "Cavo USB"
        return "Razer HyperSpeed Wireless 2.4G"

    def get_battery(self) -> BatteryInfo:
        return self._battery_cache

    def _read_battery(self) -> BatteryInfo:
        # Priority 1: OpenRazer client
        if self._openrazer_dev and hasattr(self._openrazer_dev, "battery_level"):
            try:
                lvl = int(self._openrazer_dev.battery_level)
                is_chg = bool(getattr(self._openrazer_dev, "is_charging", False))
                # OpenRazer returns 0 or negative when sleeping/offline
                if lvl >= 0:
                    self._last_known_battery = lvl
                    status = "In carica" if is_chg else "In uso"
                    return BatteryInfo(percentage=lvl, is_charging=is_chg, status=status, supported=True)
            except Exception as e:
                logger.debug("OpenRazer battery read failed: %s", e)

        # Priority 2: sysfs razermouse
        if self._sysfs_dir:
            charge_file = os.path.join(self._sysfs_dir, "charge_level")
            status_file = os.path.join(self._sysfs_dir, "charge_status")
            if os.path.exists(charge_file):
                try:
                    with open(charge_file, "r") as f:
                        raw = int(f.read().strip())
                    is_chg = False
                    if os.path.exists(status_file):
                        with open(status_file, "r") as f:
                            is_chg = int(f.read().strip()) != 0

                    pct = int(round(raw / 255.0 * 100))
                    self._last_known_battery = pct
                    status = "In carica" if is_chg else "In uso"
                    return BatteryInfo(percentage=pct, is_charging=is_chg, status=status, supported=True)
                except Exception as e:
                    logger.debug("sysfs battery read failed: %s", e)

        if self._last_known_battery is not None:
            return BatteryInfo(percentage=self._last_known_battery, is_charging=False, status="Standby", supported=True)

        return BatteryInfo(percentage=None, status="Standby / Inattivo", supported=True)

    # --- DPI & Polling Rate Controls ---

    def get_dpi(self) -> Tuple[int, int]:
        """Return current (dpi_x, dpi_y)."""
        if self._openrazer_dev and hasattr(self._openrazer_dev, "dpi"):
            try:
                return self._openrazer_dev.dpi
            except Exception:
                pass
        if self._sysfs_dir:
            dpi_file = os.path.join(self._sysfs_dir, "dpi")
            if os.path.exists(dpi_file):
                try:
                    with open(dpi_file, "r") as f:
                        parts = [int(x) for x in f.read().strip().split()]
                        return (parts[0], parts[1] if len(parts) > 1 else parts[0])
                except Exception:
                    pass
        return (800, 800)

    def set_dpi(self, dpi: int) -> bool:
        """Set mouse DPI resolution."""
        dpi = max(100, min(26000, dpi))
        if self._openrazer_dev and hasattr(self._openrazer_dev, "dpi"):
            try:
                self._openrazer_dev.dpi = (dpi, dpi)
                return True
            except Exception:
                pass

        if self._sysfs_dir:
            dpi_file = os.path.join(self._sysfs_dir, "dpi")
            if os.path.exists(dpi_file):
                try:
                    with open(dpi_file, "w") as f:
                        f.write(f"{dpi} {dpi}")
                    return True
                except Exception:
                    pass
        return False

    def get_poll_rate(self) -> int:
        """Return polling rate in Hz (e.g. 1000)."""
        if self._openrazer_dev and hasattr(self._openrazer_dev, "poll_rate"):
            try:
                return int(self._openrazer_dev.poll_rate)
            except Exception:
                pass
        if self._sysfs_dir:
            p_file = os.path.join(self._sysfs_dir, "poll_rate")
            if os.path.exists(p_file):
                try:
                    with open(p_file, "r") as f:
                        return int(f.read().strip())
                except Exception:
                    pass
        return 1000

    def set_poll_rate(self, rate: int) -> bool:
        """Set polling rate (125, 250, 500, 1000 Hz)."""
        valid_rates = (125, 250, 500, 1000, 2000, 4000, 8000)
        if rate not in valid_rates:
            return False

        if self._openrazer_dev and hasattr(self._openrazer_dev, "poll_rate"):
            try:
                self._openrazer_dev.poll_rate = rate
                return True
            except Exception:
                pass

        if self._sysfs_dir:
            p_file = os.path.join(self._sysfs_dir, "poll_rate")
            if os.path.exists(p_file):
                try:
                    with open(p_file, "w") as f:
                        f.write(str(rate))
                    return True
                except Exception:
                    pass
        return False

    def get_capabilities(self) -> Dict[str, Any]:
        return {
            "battery": True,
            "dpi": True,
            "poll_rate": True,
            "rgb": False,  # Esports lightweight model, no RGB LEDs
        }
