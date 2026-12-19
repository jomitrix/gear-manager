pub mod logitech_g515;
pub mod per_key_effects;
pub mod razer_headset;
pub mod razer_mouse;

use crate::config::{load_config, save_config, GearConfig, GearProfile};
use crate::models::{DeviceStatus, SystemSummary};
use logitech_g515::LogitechG515Device;
use razer_headset::RazerBlackSharkDevice;
use razer_mouse::RazerDeathAdderDevice;
use std::collections::HashSet;
use std::process::Command;

pub struct DeviceManager {
    pub g515: LogitechG515Device,
    pub deathadder: RazerDeathAdderDevice,
    pub blackshark: RazerBlackSharkDevice,
    pub config: GearConfig,
    notified_low_battery: HashSet<String>,
}

impl DeviceManager {
    pub fn new() -> Self {
        let config = load_config();
        let mut mgr = Self {
            g515: LogitechG515Device::new(),
            deathadder: RazerDeathAdderDevice::new(),
            blackshark: RazerBlackSharkDevice::new(),
            config,
            notified_low_battery: HashSet::new(),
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
        let cfg = self.config.g515.clone();
        let ok = self.g515.apply_config(&cfg);
        if ok {
            self.g515.just_came_online = false;
            match cfg.effect.to_lowercase().as_str() {
                "reactive" | "reattivo" | "echopress" => {
                    eprintln!(
                        "✨ Effetto G515 applicato: reactive (base {} {}%, tocco {} {}%, in {}ms / hold {}ms / out {}ms)",
                        cfg.color, cfg.brightness, cfg.reactive_color, cfg.reactive_brightness,
                        cfg.reactive_fade_in_ms, cfg.reactive_duration_ms, cfg.reactive_fade_out_ms
                    );
                }
                "reactive_rainbow" | "rainbow_reactive" => {
                    eprintln!(
                        "✨ Effetto G515 applicato: reactive_rainbow (base {} {}%, tocco {}%, in {}ms / hold {}ms / out {}ms)",
                        cfg.color, cfg.brightness, cfg.reactive_brightness,
                        cfg.reactive_fade_in_ms, cfg.reactive_duration_ms, cfg.reactive_fade_out_ms
                    );
                }
                "ripple" | "onda_tocco" => {
                    eprintln!(
                        "✨ Effetto G515 applicato: ripple (base {} {}%, onda {} {}%, vel {})",
                        cfg.color, cfg.brightness, cfg.reactive_color, cfg.reactive_brightness, cfg.speed
                    );
                }
                "heatmap" | "mappa_termica" => {
                    eprintln!(
                        "✨ Effetto G515 applicato: heatmap (base {} {}%, intensità {}%, raffr. {})",
                        cfg.color, cfg.brightness, cfg.reactive_brightness, cfg.speed
                    );
                }
                _ => {
                    eprintln!(
                        "✨ Effetto G515 applicato: {} ({}, {}%, vel {})",
                        cfg.effect, cfg.color, cfg.brightness, cfg.speed
                    );
                }
            }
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

    pub fn apply_profile(&mut self, name: &str) -> Result<String, String> {
        let query = name.trim();
        let found = self
            .config
            .profiles
            .iter()
            .find(|p| p.name == query)
            .or_else(|| {
                self.config
                    .profiles
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(query))
            })
            .cloned();

        let Some(profile) = found else {
            return Err(format!("Profilo '{query}' non trovato"));
        };

        self.config.g515 = profile.g515;
        self.config.deathadder = profile.deathadder;
        self.config.active_profile = Some(profile.name.clone());
        save_config(&self.config);
        self.apply_saved_settings();
        eprintln!("🎨 Profilo applicato: {}", profile.name);
        Ok(profile.name)
    }

    pub fn save_profile(&mut self, name: &str) -> Result<String, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Il nome del profilo non può essere vuoto".into());
        }
        let new_prof = GearProfile {
            name: trimmed.to_string(),
            g515: self.config.g515.clone(),
            deathadder: self.config.deathadder.clone(),
        };

        if let Some(existing) = self
            .config
            .profiles
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(trimmed))
        {
            *existing = new_prof;
        } else {
            self.config.profiles.push(new_prof);
        }
        self.config.active_profile = Some(trimmed.to_string());
        if save_config(&self.config) {
            Ok(trimmed.to_string())
        } else {
            Err("Impossibile salvare il profilo su disco".into())
        }
    }

    pub fn delete_profile(&mut self, name: &str) -> Result<String, String> {
        let trimmed = name.trim();
        let before = self.config.profiles.len();
        self.config
            .profiles
            .retain(|p| !p.name.eq_ignore_ascii_case(trimmed));
        if self.config.profiles.len() == before {
            return Err(format!("Profilo '{trimmed}' non trovato"));
        }
        if let Some(ref active) = self.config.active_profile {
            if active.eq_ignore_ascii_case(trimmed) {
                self.config.active_profile = None;
            }
        }
        save_config(&self.config);
        Ok(trimmed.to_string())
    }

    pub fn reset_low_battery_alerts(&mut self) {
        self.notified_low_battery.clear();
    }

    pub fn check_low_battery_notifications(&mut self) {
        if !self.config.general.low_battery_notify {
            self.notified_low_battery.clear();
            return;
        }

        let threshold = self.config.general.low_battery_threshold.clamp(5, 50);
        let reset_at = threshold.saturating_add(5).min(100);

        let checks = [
            (
                "logitech_g515",
                "Logitech G515 TKL",
                "⌨️",
                self.is_managed("logitech_g515"),
                self.g515.is_online,
                self.g515.battery_cache.clone(),
            ),
            (
                "razer_deathadder",
                "Razer DeathAdder V3",
                "🖱️",
                self.is_managed("razer_deathadder"),
                self.deathadder.is_online,
                self.deathadder.battery_cache.clone(),
            ),
            (
                "razer_blackshark",
                "Razer BlackShark V2 HS",
                "🎧",
                self.is_managed("razer_blackshark"),
                self.blackshark.is_online,
                self.blackshark.battery_cache.clone(),
            ),
        ];

        for (id, name, icon, managed, online, bat) in checks {
            if !managed || !online {
                continue;
            }
            let Some(pct) = bat.percentage else {
                continue;
            };
            if bat.is_charging || pct >= reset_at {
                self.notified_low_battery.remove(id);
            } else if pct <= threshold && !self.notified_low_battery.contains(id) {
                let title = format!("Batteria scarica — {name}");
                let body = format!(
                    "{icon} {name} è al {pct}% di batteria. Collega il cavo per ricaricare."
                );
                send_desktop_notification(&title, &body);
                self.notified_low_battery.insert(id.to_string());
                eprintln!("🪫 [Gear Manager] Notifica batteria scarica inviata: {name} ({pct}%)");
            }
        }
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
        let g = &self.config.g515;
        let g515_extra = match g.effect.to_lowercase().as_str() {
            "reactive" | "reattivo" | "echopress" => format!(
                "LED: Reattivo (base {} {}%, tocco {} {}%, {}/{}/{}ms)",
                g.color, g.brightness, g.reactive_color, g.reactive_brightness,
                g.reactive_fade_in_ms, g.reactive_duration_ms, g.reactive_fade_out_ms
            ),
            "reactive_rainbow" | "rainbow_reactive" => format!(
                "LED: Arcobaleno Reattivo (base {} {}%, tocco {}%, {}/{}/{}ms)",
                g.color, g.brightness, g.reactive_brightness,
                g.reactive_fade_in_ms, g.reactive_duration_ms, g.reactive_fade_out_ms
            ),
            "ripple" | "onda_tocco" => format!(
                "LED: Ripple (base {} {}%, onda {} {}%, vel {})",
                g.color, g.brightness, g.reactive_color, g.reactive_brightness, g.speed
            ),
            "heatmap" | "mappa_termica" => format!(
                "LED: Heatmap (base {} {}%, intensità {}%, raffr. {})",
                g.color, g.brightness, g.reactive_brightness, g.speed
            ),
            "off" | "spento" | "disabled" => "LED: Spento".into(),
            _ => format!("LED: {} ({}, {}%)", g.effect, g.color, g.brightness),
        };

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
            extra_info: Some(g515_extra),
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
        if let Some(ref prof) = self.config.active_profile {
            tip_lines.push(format!("🎨 Profilo attivo: {prof}"));
        }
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

fn send_desktop_notification(title: &str, body: &str) {
    // Prefer standard notify-send if present, otherwise call org.freedesktop.Notifications via busctl
    let spawned = Command::new("notify-send")
        .args([
            "-u",
            "normal",
            "-a",
            "Gear Manager",
            "-i",
            "battery-caution",
            title,
            body,
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();

    if spawned.is_err() {
        let _ = Command::new("busctl")
            .args([
                "--user",
                "call",
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications",
                "Notify",
                "susssasa{sv}i",
                "Gear Manager",
                "0",
                "battery-caution",
                title,
                body,
                "0",
                "0",
                "8000",
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}
