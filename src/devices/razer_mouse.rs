use crate::models::BatteryInfo;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub struct RazerDeathAdderDevice {
    pub sysfs_path: Option<PathBuf>,
    pub last_known_battery: Option<u8>,
    pub battery_cache: BatteryInfo,
    pub is_online: bool,
}

impl RazerDeathAdderDevice {
    pub fn new() -> Self {
        let mut dev = Self {
            sysfs_path: None,
            last_known_battery: None,
            battery_cache: BatteryInfo::unknown("Inizializzazione..."),
            is_online: false,
        };
        dev.refresh();
        dev
    }

    pub fn is_connected(&self) -> bool {
        self.sysfs_path.is_some()
    }

    pub fn connection_info(&self) -> &str {
        if !self.is_connected() {
            "Disconnesso"
        } else {
            "Razer HyperSpeed Wireless 2.4G"
        }
    }

    fn find_sysfs(&self) -> Option<PathBuf> {
        let patterns = [
            "/sys/bus/hid/devices/*:1532:00C5*/charge_level",
            "/sys/bus/hid/devices/*:1532:00C4*/charge_level",
            "/sys/bus/hid/drivers/razermouse/*/charge_level",
        ];

        for pat in patterns {
            if let Ok(entries) = glob::glob(pat) {
                for entry in entries.flatten() {
                    if let Some(parent) = entry.parent() {
                        return Some(parent.to_path_buf());
                    }
                }
            }
        }

        // Also check if any razer device directory exists even without charge_level
        if let Ok(entries) = glob::glob("/sys/bus/hid/devices/*:1532:00C5*") {
            for entry in entries.flatten() {
                return Some(entry);
            }
        }

        None
    }

    fn read_battery_dbus(&self) -> Option<(u8, bool)> {
        // Query OpenRazer daemon via busctl if sysfs is not directly available
        let out = Command::new("busctl")
            .args(["--user", "tree", "org.razer"])
            .output()
            .ok()?;
        let tree = String::from_utf8_lossy(&out.stdout);
        for line in tree.lines() {
            if let Some(idx) = line.find("/org/razer/device/") {
                let dev_path = line[idx..].trim();
                let bat_out = Command::new("busctl")
                    .args(["--user", "call", "org.razer", dev_path, "razer.device.power", "getBattery"])
                    .output()
                    .ok()?;
                let resp = String::from_utf8_lossy(&bat_out.stdout);
                // output is like "d 100"
                if let Some(val_str) = resp.strip_prefix("d ") {
                    if let Ok(val) = val_str.trim().parse::<f64>() {
                        let is_chg = Command::new("busctl")
                            .args(["--user", "call", "org.razer", dev_path, "razer.device.power", "isCharging"])
                            .output()
                            .ok()
                            .map(|o| String::from_utf8_lossy(&o.stdout).contains("true"))
                            .unwrap_or(false);
                        if val > 0.0 || is_chg {
                            let pct = val.round().clamp(0.0, 100.0) as u8;
                            return Some((pct, is_chg));
                        }
                    }
                }
            }
        }
        None
    }

    pub fn refresh(&mut self) {
        self.sysfs_path = self.find_sysfs();

        if let Some(ref path) = self.sysfs_path {
            let charge_file = path.join("charge_level");
            let status_file = path.join("charge_status");

            if charge_file.exists() {
                if let Ok(s) = fs::read_to_string(&charge_file) {
                    if let Ok(raw) = s.trim().parse::<f32>() {
                        let raw_pct = (raw / 255.0 * 100.0).round().clamp(0.0, 100.0) as u8;
                        let mut is_chg = false;
                        if status_file.exists() {
                            if let Ok(st) = fs::read_to_string(&status_file) {
                                is_chg = st.trim() == "1";
                            }
                        }

                        if raw_pct > 0 || is_chg {
                            self.last_known_battery = Some(raw_pct);
                            self.is_online = true;
                            self.battery_cache = BatteryInfo {
                                percentage: Some(raw_pct),
                                is_charging: is_chg,
                                status: if is_chg { "In carica".into() } else { "In uso".into() },
                                supported: true,
                            };
                            return;
                        } else {
                            // Dongle connected but mouse in standby/asleep
                            self.is_online = false;
                            self.battery_cache = BatteryInfo {
                                percentage: self.last_known_battery,
                                is_charging: false,
                                status: "Standby / Inattivo".into(),
                                supported: true,
                            };
                            return;
                        }
                    }
                }
            }
        }

        // Check OpenRazer D-Bus fallback
        if let Some((pct, is_chg)) = self.read_battery_dbus() {
            self.last_known_battery = Some(pct);
            self.is_online = true;
            self.battery_cache = BatteryInfo {
                percentage: Some(pct),
                is_charging: is_chg,
                status: if is_chg { "In carica".into() } else { "In uso".into() },
                supported: true,
            };
            return;
        }

        if let Some(p) = self.last_known_battery {
            self.is_online = false;
            self.battery_cache = BatteryInfo {
                percentage: Some(p),
                is_charging: false,
                status: "Standby".into(),
                supported: true,
            };
        } else {
            self.is_online = false;
            self.battery_cache = BatteryInfo::unknown(if self.is_connected() {
                "Standby / Inattivo"
            } else {
                "Non collegato"
            });
        }
    }

    pub fn get_dpi(&self) -> u32 {
        if let Some(ref path) = self.sysfs_path {
            let dpi_file = path.join("dpi");
            if let Ok(s) = fs::read_to_string(dpi_file) {
                let parts: Vec<&str> = s.trim().split(':').collect();
                if let Some(first) = parts.first() {
                    if let Ok(d) = first.parse::<u32>() {
                        if d > 0 {
                            return d;
                        }
                    }
                }
            }
        }
        1000
    }

    pub fn set_dpi(&self, dpi: u32) -> bool {
        let val = dpi.clamp(100, 26000);
        if let Some(ref path) = self.sysfs_path {
            let dpi_file = path.join("dpi");
            if dpi_file.exists() {
                let text = format!("{val}:{val}");
                if fs::write(dpi_file, text).is_ok() {
                    return true;
                }
            }
        }

        // Try OpenRazer D-Bus
        if let Ok(out) = Command::new("busctl").args(["--user", "tree", "org.razer"]).output() {
            let tree = String::from_utf8_lossy(&out.stdout);
            for line in tree.lines() {
                if let Some(idx) = line.find("/org/razer/device/") {
                    let dev_path = line[idx..].trim();
                    let _ = Command::new("busctl")
                        .args([
                            "--user",
                            "call",
                            "org.razer",
                            dev_path,
                            "razer.device.dpi",
                            "setDPI",
                            "qq",
                            &val.to_string(),
                            &val.to_string(),
                        ])
                        .output();
                    return true;
                }
            }
        }

        false
    }

    pub fn get_poll_rate(&self) -> u32 {
        if let Some(ref path) = self.sysfs_path {
            let poll_file = path.join("poll_rate");
            if let Ok(s) = fs::read_to_string(poll_file) {
                if let Ok(r) = s.trim().parse::<u32>() {
                    if r > 0 {
                        return r;
                    }
                }
            }
        }
        1000
    }

    pub fn set_poll_rate(&self, rate: u32) -> bool {
        if let Some(ref path) = self.sysfs_path {
            let poll_file = path.join("poll_rate");
            if poll_file.exists() {
                if fs::write(poll_file, rate.to_string()).is_ok() {
                    return true;
                }
            }
        }

        // OpenRazer D-Bus
        if let Ok(out) = Command::new("busctl").args(["--user", "tree", "org.razer"]).output() {
            let tree = String::from_utf8_lossy(&out.stdout);
            for line in tree.lines() {
                if let Some(idx) = line.find("/org/razer/device/") {
                    let dev_path = line[idx..].trim();
                    let _ = Command::new("busctl")
                        .args([
                            "--user",
                            "call",
                            "org.razer",
                            dev_path,
                            "razer.device.misc",
                            "setPollRate",
                            "q",
                            &rate.to_string(),
                        ])
                        .output();
                    return true;
                }
            }
        }

        false
    }
}
