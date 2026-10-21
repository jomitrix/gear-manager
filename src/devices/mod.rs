pub mod logitech_g515;
pub mod razer_headset;
pub mod razer_mouse;

use crate::config::{load_config, save_config, GearConfig};
use crate::models::{DeviceStatus, SystemSummary};
use logitech_g515::LogitechG515Device;
use razer_headset::RazerBlackSharkDevice;
use razer_mouse::RazerDeathAdderDevice;

pub struct DeviceManager {
    pub g515: LogitechG515Device,
    pub deathadder: RazerDeathAdderDevice,
    pub blackshark: RazerBlackSharkDevice,
    pub config: GearConfig,
}

impl DeviceManager {
    pub fn new() -> Self {
        let config = load_config();
        let mut mgr = Self {
            g515: LogitechG515Device::new(),
            deathadder: RazerDeathAdderDevice::new(),
            blackshark: RazerBlackSharkDevice::new(),
            config,
        };
        mgr.apply_saved_settings();
        mgr
    }

    pub fn is_managed(&self, dev_id: &str) -> bool {
        self.config.managed_devices.iter().any(|d| d == dev_id)
    }

    pub fn set_managed(&mut self, dev_id: &str, managed: bool) -> bool {
        let mut list = self.config.managed_devices.clone();
        if managed {
            if !list.contains(&dev_id.to_string()) {
                list.push(dev_id.to_string());
            }
        } else {
            list.retain(|d| d != dev_id);
        }
        self.config.managed_devices = list;
        save_config(&self.config)
    }

    pub fn apply_saved_keyboard_settings(&mut self) -> bool {
        if !self.is_managed("logitech_g515") {
            return false;
        }
        let eff = self.config.g515.effect.clone();
        let col = self.config.g515.color.clone();
        let bri = self.config.g515.brightness;
        let spd = self.config.g515.speed;
        let dir = self.config.g515.direction.clone();
        let ok = self.g515.apply_effect(&eff, &col, bri, spd, &dir);
        if ok {
            eprintln!("✨ Effetto G515 riapplicato con successo: {eff} ({col}, {bri}%, spd {spd})");
        }
        ok
    }

    pub fn apply_saved_mouse_settings(&mut self) -> bool {
        if !self.is_managed("razer_deathadder") {
            return false;
        }
        let dpi = self.config.deathadder.dpi;
        let poll = self.config.deathadder.poll_rate;
        let ok_dpi = self.deathadder.set_dpi(dpi);
        let ok_poll = self.deathadder.set_poll_rate(poll);
        ok_dpi || ok_poll
    }

    pub fn apply_saved_settings(&mut self) {
        self.apply_saved_keyboard_settings();
        self.apply_saved_mouse_settings();
    }

    pub fn refresh_all(&mut self) {
        if self.is_managed("logitech_g515") {
            self.g515.refresh();
            if self.g515.just_came_online {
                eprintln!("⚡ G515 tornata online: ripristino impostazioni LED...");
                self.apply_saved_keyboard_settings();
                self.g515.just_came_online = false;
            }
        }

        if self.is_managed("razer_deathadder") {
            self.deathadder.refresh();
        }

        if self.is_managed("razer_blackshark") {
            self.blackshark.refresh();
        }
    }

    pub fn get_summary(&self) -> SystemSummary {
        let mut devices = Vec::new();

        // 1. G515
        devices.push(DeviceStatus {
            id: "logitech_g515".into(),
            name: "Logitech G515 TKL Lightspeed".into(),
            device_type: "Tastiera".into(),
            icon: "⌨️".into(),
            is_connected: self.g515.is_connected(),
            is_online: self.g515.is_online,
            is_managed: self.is_managed("logitech_g515"),
            connection_info: self.g515.connection_info().into(),
            battery: self.g515.battery_cache.clone(),
            extra_info: Some(format!(
                "LED: {} ({}, {}%)",
                self.config.g515.effect, self.config.g515.color, self.config.g515.brightness
            )),
        });

        // 2. DeathAdder V3
        let dpi = self.deathadder.get_dpi();
        let poll = self.deathadder.get_poll_rate();
        devices.push(DeviceStatus {
            id: "razer_deathadder".into(),
            name: "Razer DeathAdder V3 HyperSpeed".into(),
            device_type: "Mouse".into(),
            icon: "🖱️".into(),
            is_connected: self.deathadder.is_connected(),
            is_online: self.deathadder.is_online,
            is_managed: self.is_managed("razer_deathadder"),
            connection_info: self.deathadder.connection_info().into(),
            battery: self.deathadder.battery_cache.clone(),
            extra_info: Some(format!("DPI: {dpi} | Polling: {poll} Hz")),
        });

        // 3. BlackShark V2
        let extra_audio = self.blackshark.volume.map(|v| {
            let mute = if self.blackshark.mic_muted { " (MUTATO)" } else { "" };
            format!("Volume: {v}%{mute}")
        });
        devices.push(DeviceStatus {
            id: "razer_blackshark".into(),
            name: "Razer BlackShark V2 HyperSpeed".into(),
            device_type: "Cuffie".into(),
            icon: "🎧".into(),
            is_connected: self.blackshark.is_connected(),
            is_online: self.blackshark.is_online,
            is_managed: self.is_managed("razer_blackshark"),
            connection_info: self.blackshark.connection_info().into(),
            battery: self.blackshark.battery_cache.clone(),
            extra_info: extra_audio,
        });

        // Build Tray text (single line for Waybar / Polybar)
        let mut tray_parts = Vec::new();
        for d in &devices {
            if d.is_managed {
                let short = d.name.replace("Logitech ", "").replace("Razer ", "");
                tray_parts.push(format!("{} {}: {}", d.icon, short, d.battery.display_text()));
            }
        }
        let tray_text = if tray_parts.is_empty() {
            "Nessuna periferica".into()
        } else {
            tray_parts.join(" | ")
        };

        // Build Tooltip (multiline for SNI hover)
        let mut tip_lines = vec![
            "⚡ Gear Manager — Stato Periferiche".to_string(),
            "─────────────────────────────────".to_string(),
        ];
        for d in &devices {
            if d.is_managed {
                let short = d.name.replace("Logitech ", "").replace("Razer ", "");
                let chg = if d.battery.is_charging { " ⚡" } else { "" };
                let pct_str = match d.battery.percentage {
                    Some(p) => format!("{p}%{chg}"),
                    None => "--".into(),
                };
                tip_lines.push(format!("{} {:<16} {:>4} ({})", d.icon, short, pct_str, d.battery.status));
            }
        }
        tip_lines.push("─────────────────────────────────".to_string());
        tip_lines.push("Clicca per aprire il pannello di controllo".to_string());

        let tooltip = tip_lines.join("\n");

        SystemSummary {
            devices,
            tray_text,
            tooltip,
        }
    }
}
