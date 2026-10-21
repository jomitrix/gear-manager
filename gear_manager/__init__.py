"""Gear Manager - Unified Desk Setup Management (Keyboard, Mouse, Headset)."""

__version__ = "2.0.0"
__app_name__ = "Gear Manager"

from .manager import DeviceManager
from .models import DeviceType, BatteryInfo, BaseDevice

__all__ = ["DeviceManager", "DeviceType", "BatteryInfo", "BaseDevice", "__version__", "__app_name__"]
