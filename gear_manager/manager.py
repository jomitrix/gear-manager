"""Central Device Manager orchestrating all connected peripherals."""

import logging
from typing import Any, Dict, List, Optional

from .config import load_config, save_config
from .devices.logitech_g515 import LogitechG515Device
from .devices.razer_headset import RazerBlackSharkDevice
from .devices.razer_mouse import RazerDeathAdderDevice
from .models import BaseDevice, BatteryInfo

logger = logging.getLogger("gear.manager")


class DeviceManager:
    """Manages peripheral detection, user selection, and unified battery monitoring."""

    def __init__(self):
        self.config = load_config()
        self.devices: Dict[str, BaseDevice] = {}

        # Instantiate device drivers
        self._init_drivers()

        # Load user's managed device preferences
        self._sync_managed_list()

        # Apply saved keyboard and mouse settings on startup
        self.apply_saved_settings()

    def _init_drivers(self) -> None:
        self.devices["logitech_g515"] = LogitechG515Device()
        self.devices["razer_deathadder"] = RazerDeathAdderDevice()
        self.devices["razer_blackshark"] = RazerBlackSharkDevice()

    def _sync_managed_list(self) -> None:
        managed = self.config.get("managed_devices", ["logitech_g515", "razer_deathadder", "razer_blackshark"])
        for dev_id, dev in self.devices.items():
            dev.is_managed = dev_id in managed

    def apply_saved_keyboard_settings(self) -> bool:
        """Apply last saved lighting effect to Logitech G515 keyboard."""
        kb = self.get_device("logitech_g515")
        if not kb or not kb.is_managed or not kb.is_connected:
            return False
        g_cfg = self.config.get("g515", {})
        eff = g_cfg.get("effect", "static")
        col = g_cfg.get("color", "#00B8FC")
        bri = g_cfg.get("brightness", 100)
        spd = g_cfg.get("speed", 5)
        direction = g_cfg.get("direction", "Da Sinistra a Destra")
        try:
            ok = kb.apply_effect(eff, color_hex=col, brightness=bri, speed=spd, direction=direction)
            if ok:
                logger.info("Impostazioni G515 ripristinate con successo (%s, %s, %s%%)", eff, col, bri)
            return ok
        except Exception as e:
            logger.debug("Errore applicazione impostazioni tastiera: %s", e)
            return False

    def apply_saved_settings(self) -> None:
        """Apply last saved lighting effect and mouse settings on startup."""
        self.apply_saved_keyboard_settings()

        mouse = self.get_device("razer_deathadder")
        if mouse and mouse.is_managed:
            m_cfg = self.config.get("deathadder", {})
            dpi = m_cfg.get("dpi")
            poll = m_cfg.get("poll_rate")
            if dpi:
                try:
                    mouse.set_dpi(dpi)
                except Exception:
                    pass
            if poll:
                try:
                    mouse.set_poll_rate(poll)
                except Exception:
                    pass

    def refresh_all(self) -> None:
        """Poll and refresh all devices."""
        for dev in self.devices.values():
            try:
                dev.refresh()
            except Exception as e:
                logger.debug("Error refreshing %s: %s", dev.name, e)

        # Automatically re-apply saved keyboard lighting when G515 returns online
        kb = self.get_device("logitech_g515")
        if kb and getattr(kb, "just_came_online", False):
            logger.info("Logitech G515 è tornata online: riapplicazione automatica impostazioni LED...")
            self.apply_saved_keyboard_settings()
            kb.just_came_online = False

    def get_all_devices(self) -> List[BaseDevice]:
        return list(self.devices.values())

    def get_managed_devices(self) -> List[BaseDevice]:
        return [d for d in self.devices.values() if d.is_managed]

    def get_device(self, dev_id: str) -> Optional[BaseDevice]:
        return self.devices.get(dev_id)

    def set_device_managed(self, dev_id: str, managed: bool) -> None:
        """Enable or disable management for a specific peripheral."""
        if dev_id in self.devices:
            self.devices[dev_id].is_managed = managed
            managed_list = [d.device_id for d in self.devices.values() if d.is_managed]
            self.config["managed_devices"] = managed_list
            save_config(self.config)

    def get_tray_tooltip(self) -> str:
        """Generate formatted multi-line battery summary for tray tooltip on hover."""
        lines = ["⚡ Gear Manager — Stato Periferiche", "─────────────────────────────────"]
        managed = self.get_managed_devices()
        if not managed:
            lines.append("Nessuna periferica selezionata.")
        else:
            for dev in managed:
                bat = dev.get_battery()
                icon = dev.icon
                short_name = dev.name.replace("Logitech ", "").replace("Razer ", "")
                if bat.percentage is not None:
                    chg_mark = " ⚡" if bat.is_charging else ""
                    lines.append(f"{icon} {short_name:<16} {bat.percentage:>3}%{chg_mark} ({bat.status})")
                else:
                    lines.append(f"{icon} {short_name:<16}  -- ({bat.status})")

        lines.append("─────────────────────────────────")
        lines.append("Clicca per aprire il pannello di controllo")
        return "\n".join(lines)

    def get_tray_short_text(self) -> str:
        """Generate compact status string (e.g. '⌨ 74% • 🖱 89% • 🎧 --')."""
        parts = []
        for dev in self.get_managed_devices():
            bat = dev.get_battery()
            if bat.percentage is not None:
                chg = "⚡" if bat.is_charging else ""
                parts.append(f"{dev.icon} {bat.percentage}%{chg}")
            else:
                parts.append(f"{dev.icon} --")
        return " • ".join(parts) if parts else "Gear Manager"

    def get_summary_dict(self) -> Dict[str, Any]:
        """Return structured dictionary for JSON / Waybar / Polybar consumers."""
        data = {
            "managed_devices": [],
            "tray_text": self.get_tray_short_text(),
            "tooltip": self.get_tray_tooltip(),
        }
        for dev in self.get_managed_devices():
            bat = dev.get_battery()
            data["managed_devices"].append(
                {
                    "id": dev.device_id,
                    "name": dev.name,
                    "type": dev.device_type.value,
                    "icon": dev.icon,
                    "connected": dev.is_connected,
                    "online": dev.is_online,
                    "connection": dev.connection_info,
                    "battery": {
                        "percentage": bat.percentage,
                        "charging": bat.is_charging,
                        "status": bat.status,
                        "supported": bat.supported,
                    },
                }
            )
        return data
