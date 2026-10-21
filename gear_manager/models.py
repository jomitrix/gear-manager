"""Unified device and battery data models for Gear Manager."""

from dataclasses import dataclass
from enum import Enum
from typing import Any, Dict, Optional


class DeviceType(Enum):
    KEYBOARD = "keyboard"
    MOUSE = "mouse"
    HEADSET = "headset"

    @property
    def label(self) -> str:
        if self == DeviceType.KEYBOARD:
            return "Tastiera"
        elif self == DeviceType.MOUSE:
            return "Mouse"
        elif self == DeviceType.HEADSET:
            return "Cuffie"
        return "Altro"

    @property
    def emoji(self) -> str:
        if self == DeviceType.KEYBOARD:
            return "⌨️"
        elif self == DeviceType.MOUSE:
            return "🖱️"
        elif self == DeviceType.HEADSET:
            return "🎧"
        return "🔌"


@dataclass
class BatteryInfo:
    percentage: Optional[int] = None
    is_charging: bool = False
    status: str = "Non disponibile"
    supported: bool = True

    @property
    def display_text(self) -> str:
        if self.percentage is None:
            return f"-- ({self.status})"
        charge_sym = "⚡ " if self.is_charging else ""
        return f"{charge_sym}{self.percentage}% ({self.status})"

    @property
    def short_text(self) -> str:
        if self.percentage is None:
            return self.status
        charge_sym = "⚡" if self.is_charging else ""
        return f"{self.percentage}%{charge_sym}"


class BaseDevice:
    """Abstract interface representing a manageable gaming peripheral."""

    device_id: str
    name: str
    device_type: DeviceType
    icon: str
    is_managed: bool = True

    def refresh(self) -> None:
        """Poll or refresh device state."""
        raise NotImplementedError

    @property
    def is_connected(self) -> bool:
        """Return True if the hardware/dongle is connected to the PC."""
        raise NotImplementedError

    @property
    def is_online(self) -> bool:
        """Return True if the wireless peripheral is awake and responding."""
        return self.is_connected

    @property
    def connection_info(self) -> str:
        """Human-readable connection mode (e.g. 'Lightspeed Wireless 2.4G', 'USB Cavo')."""
        raise NotImplementedError

    def get_battery(self) -> BatteryInfo:
        """Return latest battery information."""
        raise NotImplementedError

    def get_capabilities(self) -> Dict[str, Any]:
        """Return capabilities dictionary (RGB, DPI, battery, etc.)."""
        return {}
