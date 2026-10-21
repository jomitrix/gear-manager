use crate::models::BatteryInfo;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::process::Command;

const RAZER_VID: u16 = 0x1532;
const BLACKSHARK_V2_HS_DONGLE_PID: u16 = 0x0565;
const BLACKSHARK_V2_HS_WIRED_PID: u16 = 0x0566;
const BLACKSHARK_V2_PRO_PID: u16 = 0x0555;

const REPORT_ID: u8 = 0x02;
const DOMAIN_VENDOR: u8 = 0x80;
const CMD_BATTERY: u8 = 0x21;
const CMD_CHARGING: u8 = 0x2A;

pub struct RazerBlackSharkDevice {
    pub node: Option<PathBuf>,
    pub pid: u16,
    pub last_known_battery: Option<u8>,
    pub battery_cache: BatteryInfo,
    pub is_online: bool,
    pub volume: Option<u8>,
    pub mic_muted: bool,
}

impl RazerBlackSharkDevice {
    pub fn new() -> Self {
        let mut dev = Self {
            node: None,
            pid: 0,
            last_known_battery: None,
            battery_cache: BatteryInfo::unknown("Inizializzazione..."),
            is_online: false,
            volume: None,
            mic_muted: false,
        };
        dev.refresh();
        dev
    }

    pub fn is_connected(&self) -> bool {
        self.node.is_some()
    }

    pub fn connection_info(&self) -> &str {
        if !self.is_connected() {
            "Disconnesse"
        } else if self.pid == BLACKSHARK_V2_HS_WIRED_PID {
            "Cavo USB"
        } else {
            "Razer HyperSpeed Wireless 2.4G"
        }
    }

    fn find_node(&self) -> Option<(PathBuf, u16)> {
        if let Ok(entries) = glob::glob("/sys/class/hidraw/hidraw*/device/uevent") {
            for entry in entries.flatten() {
                if let Ok(content) = fs::read_to_string(&entry) {
                    let mut vid = 0u16;
                    let mut pid = 0u16;
                    for line in content.lines() {
                        if line.starts_with("HID_ID=") {
                            let parts: Vec<&str> = line["HID_ID=".len()..].split(':').collect();
                            if parts.len() >= 3 {
                                vid = u16::from_str_radix(parts[1], 16).unwrap_or(0);
                                pid = u16::from_str_radix(parts[2], 16).unwrap_or(0);
                            }
                        }
                    }

                    if vid == RAZER_VID
                        && (pid == BLACKSHARK_V2_HS_DONGLE_PID
                            || pid == BLACKSHARK_V2_HS_WIRED_PID
                            || pid == BLACKSHARK_V2_PRO_PID)
                    {
                        if let Some(parent) = entry.parent().and_then(|p| p.parent()) {
                            if let Some(name) = parent.file_name().and_then(|n| n.to_str()) {
                                let dev_node = PathBuf::from(format!("/dev/{name}"));
                                if OpenOptions::new().read(true).write(true).open(&dev_node).is_ok() {
                                    return Some((dev_node, pid));
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }

    fn calculate_checksum(data: &[u8]) -> u8 {
        let mut chk = REPORT_ID;
        for &b in &data[1..61] {
            chk ^= b;
        }
        chk
    }

    fn query_vendor_cmd(&self, node: &PathBuf, cmd: u8) -> Option<Vec<u8>> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(node)
            .ok()?;

        let mut packet = [0u8; 64];
        packet[0] = REPORT_ID;
        packet[1] = DOMAIN_VENDOR;
        packet[2] = cmd;
        packet[61] = Self::calculate_checksum(&packet);

        let fd = file.as_raw_fd();
        let mut drain = [0u8; 64];
        loop {
            let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            let ret = unsafe { libc::poll(&mut pfd, 1, 0) };
            if ret > 0 && (pfd.revents & libc::POLLIN) != 0 {
                let _ = file.read(&mut drain);
            } else {
                break;
            }
        }

        file.write_all(&packet).ok()?;

        let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let ret = unsafe { libc::poll(&mut pfd, 1, 150) };
        if ret > 0 && (pfd.revents & libc::POLLIN) != 0 {
            let mut buf = [0u8; 64];
            if let Ok(n) = file.read(&mut buf) {
                if n >= 4 && buf[0] == REPORT_ID && buf[1] == DOMAIN_VENDOR && buf[2] == cmd {
                    return Some(buf[..n].to_vec());
                }
            }
        }

        None
    }

    fn query_audio_info(&mut self) {
        // Query wpctl for audio sink volume
        if let Ok(out) = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output() {
            let s = String::from_utf8_lossy(&out.stdout);
            // Example: "Volume: 0.65" or "Volume: 0.65 [MUTED]"
            if let Some(vol_part) = s.strip_prefix("Volume: ") {
                let parts: Vec<&str> = vol_part.split_whitespace().collect();
                if let Some(v_str) = parts.first() {
                    if let Ok(val) = v_str.parse::<f32>() {
                        self.volume = Some((val * 100.0).round().clamp(0.0, 100.0) as u8);
                    }
                }
                self.mic_muted = s.contains("[MUTED]");
            }
        }
    }

    pub fn refresh(&mut self) {
        if let Some((n, pid)) = self.find_node() {
            self.node = Some(n);
            self.pid = pid;
        } else {
            self.node = None;
        }

        let node = match self.node.clone() {
            Some(n) => n,
            None => {
                self.is_online = false;
                self.battery_cache = BatteryInfo {
                    percentage: self.last_known_battery,
                    is_charging: false,
                    status: "Disconnesse".into(),
                    supported: true,
                };
                return;
            }
        };

        let mut detected_online = false;

        // Query battery percentage
        if let Some(rep) = self.query_vendor_cmd(&node, CMD_BATTERY) {
            let pct = rep[3];
            if pct <= 100 && pct > 0 {
                self.last_known_battery = Some(pct);
                detected_online = true;

                // Query charging status
                let is_charging = if let Some(chg_rep) = self.query_vendor_cmd(&node, CMD_CHARGING) {
                    chg_rep[3] == 0x01
                } else {
                    false
                };

                let status = if is_charging { "In carica".into() } else { "In uso".into() };

                self.battery_cache = BatteryInfo {
                    percentage: Some(pct),
                    is_charging,
                    status,
                    supported: true,
                };
            }
        }

        if !detected_online {
            if let Some(p) = self.last_known_battery {
                self.battery_cache = BatteryInfo {
                    percentage: Some(p),
                    is_charging: false,
                    status: "Standby".into(),
                    supported: true,
                };
            } else {
                self.battery_cache = BatteryInfo::unknown("Standby / Non rilevate");
            }
        }

        self.is_online = detected_online;
        self.query_audio_info();
    }
}
