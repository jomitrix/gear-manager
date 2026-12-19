use crate::models::BatteryInfo;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

const RAZER_VID: u16 = 0x1532;
const BLACKSHARK_V2_HS_DONGLE_PID: u16 = 0x0565;
const BLACKSHARK_V2_HS_WIRED_PID: u16 = 0x0566;
const BLACKSHARK_V2_HS_USBC_PID: u16 = 0x056E;
const BLACKSHARK_V2_PRO_PID: u16 = 0x0555;
const BLACKSHARK_V2_PRO_WIRED_PID: u16 = 0x0556;

// Razer MediaTek 2.4G / USB-C Vendor Protocol (Usage Page 0xFF14, Report ID 0x02, 64 bytes)
const REPORT_ID: u8 = 0x02;
const FRAME_LEN: usize = 63; // 64 bytes total with Report ID prefix
const DOMAIN_DONGLE: u8 = 0x80;
const DOMAIN_WIRED: u8 = 0x00;
const CMD_BATTERY: u8 = 0x21;
const CMD_CHARGING: u8 = 0x2A;

const VENDOR_PAGE_BYTES: [u8; 3] = [0x06, 0x14, 0xFF];
const REPORT_ID_DESC_BYTES: [u8; 2] = [0x85, 0x02];

pub struct RazerBlackSharkDevice {
    pub node: Option<PathBuf>,
    pub pid: u16,
    pub domain: u8,
    seq: u8,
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
            domain: DOMAIN_DONGLE,
            seq: 0,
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
        } else if self.pid == BLACKSHARK_V2_HS_WIRED_PID
            || self.pid == BLACKSHARK_V2_HS_USBC_PID
            || self.pid == BLACKSHARK_V2_PRO_WIRED_PID
        {
            "Cavo USB Type-C"
        } else {
            "Razer HyperSpeed Wireless 2.4G"
        }
    }

    fn find_node(&self) -> Option<(PathBuf, u16, u8)> {
        let mut fallback: Option<(PathBuf, u16, u8)> = None;

        if let Ok(entries) = glob::glob("/sys/class/hidraw/hidraw*/device/uevent") {
            for entry in entries.flatten() {
                if let Ok(content) = fs::read_to_string(&entry) {
                    let mut vid = 0u16;
                    let mut pid = 0u16;
                    let mut hid_name = String::new();
                    for line in content.lines() {
                        if let Some(rest) = line.strip_prefix("HID_ID=") {
                            let parts: Vec<&str> = rest.split(':').collect();
                            if parts.len() >= 3 {
                                vid = u16::from_str_radix(parts[1], 16).unwrap_or(0);
                                pid = u16::from_str_radix(parts[2], 16).unwrap_or(0);
                            }
                        } else if let Some(rest) = line.strip_prefix("HID_NAME=") {
                            hid_name = rest.to_lowercase();
                        }
                    }

                    let is_blackshark = vid == RAZER_VID
                        && (matches!(
                            pid,
                            BLACKSHARK_V2_HS_DONGLE_PID
                                | BLACKSHARK_V2_HS_WIRED_PID
                                | BLACKSHARK_V2_HS_USBC_PID
                                | BLACKSHARK_V2_PRO_PID
                                | BLACKSHARK_V2_PRO_WIRED_PID
                        ) || hid_name.contains("blackshark"));

                    if !is_blackshark {
                        continue;
                    }

                    let Some(dev_dir) = entry.parent() else { continue };
                    let Some(hidraw_dir) = dev_dir.parent() else { continue };
                    let Some(name) = hidraw_dir.file_name().and_then(|n| n.to_str()) else { continue };
                    let dev_node = PathBuf::from(format!("/dev/{name}"));

                    if OpenOptions::new().read(true).write(true).open(&dev_node).is_err() {
                        continue;
                    }

                    let domain = if pid == BLACKSHARK_V2_HS_USBC_PID || pid == BLACKSHARK_V2_HS_WIRED_PID {
                        DOMAIN_WIRED
                    } else {
                        DOMAIN_DONGLE
                    };

                    // Prefer the interface advertising Usage Page 0xFF14 and Report ID 0x02
                    let desc_path = dev_dir.join("report_descriptor");
                    if let Ok(desc) = fs::read(&desc_path) {
                        let has_vendor_page = desc.windows(3).any(|w| w == VENDOR_PAGE_BYTES);
                        let has_report_id = desc.windows(2).any(|w| w == REPORT_ID_DESC_BYTES);
                        if has_vendor_page && has_report_id {
                            return Some((dev_node, pid, domain));
                        }
                    }

                    if fallback.is_none() {
                        fallback = Some((dev_node, pid, domain));
                    }
                }
            }
        }
        fallback
    }

    fn build_frame(seq: u8, cmd: u8, domain: u8) -> [u8; 64] {
        let mut p = [0u8; FRAME_LEN];
        p[1] = seq;
        p[5] = 0x04; // Query payload length
        p[8] = domain;
        p[9] = cmd;

        // XOR checksum seeded with REPORT_ID (0x02) across p[0..61]
        let mut chk = REPORT_ID;
        for &b in &p[..61] {
            chk ^= b;
        }
        p[61] = chk;

        let mut frame = [0u8; 64];
        frame[0] = REPORT_ID;
        frame[1..64].copy_from_slice(&p);
        frame
    }

    fn query_vendor_cmd(&mut self, file: &mut fs::File, cmd: u8) -> Option<u8> {
        let fd = file.as_raw_fd();

        // Drain any stale HID reports before sending the query
        let mut drain = [0u8; 64];
        loop {
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ret = unsafe { libc::poll(&mut pfd, 1, 0) };
            if ret > 0 && (pfd.revents & libc::POLLIN) != 0 {
                let _ = file.read(&mut drain);
            } else {
                break;
            }
        }

        let seq = 0x60 | (self.seq & 0x1F);
        self.seq = self.seq.wrapping_add(1);

        let frame = Self::build_frame(seq, cmd, self.domain);
        file.write_all(&frame).ok()?;

        // Poll until deadline, skipping unrelated packets (e.g., volume/mute events)
        let deadline = Instant::now() + Duration::from_millis(350);
        let mut buf = [0u8; 64];
        while Instant::now() < deadline {
            let rem_ms = deadline
                .saturating_duration_since(Instant::now())
                .as_millis()
                .clamp(10, 350) as i32;
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ret = unsafe { libc::poll(&mut pfd, 1, rem_ms) };
            if ret <= 0 || (pfd.revents & libc::POLLIN) == 0 {
                break;
            }
            if let Ok(n) = file.read(&mut buf) {
                if n == 0 {
                    continue;
                }
                let d = if buf[0] == REPORT_ID { &buf[1..n] } else { &buf[..n] };
                // Response layout (after Report ID):
                // d[1] = seq, d[9] = cmd, d[10] = ACK (0x01), d[11] = count, d[12] = payload
                if d.len() >= 13 && d[1] == seq && d[9] == cmd && d[10] == 0x01 {
                    return Some(d[12]);
                }
            }
        }

        None
    }

    fn query_sysfs_fallback(&self) -> Option<(u8, bool)> {
        if let Ok(entries) = glob::glob("/sys/bus/hid/drivers/razer*/*1532:056*/charge_level") {
            for entry in entries.flatten() {
                if let Ok(s) = fs::read_to_string(&entry) {
                    if let Ok(raw) = s.trim().parse::<f32>() {
                        let pct = if raw > 100.0 {
                            (raw / 255.0 * 100.0).round().clamp(0.0, 100.0) as u8
                        } else {
                            raw.round().clamp(0.0, 100.0) as u8
                        };
                        let is_chg = entry
                            .parent()
                            .and_then(|p| fs::read_to_string(p.join("charge_status")).ok())
                            .map(|st| st.trim() != "0" && !st.trim().is_empty())
                            .unwrap_or(false);
                        if pct > 0 || is_chg {
                            return Some((pct, is_chg));
                        }
                    }
                }
            }
        }
        None
    }

    fn query_audio_info(&mut self) {
        // Parse `wpctl status` for the BlackShark sink/source first
        if let Ok(out) = Command::new("wpctl").args(["status"]).output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                let mut in_sources = false;
                let mut found_sink = false;
                for line in s.lines() {
                    if line.contains("Sources:") {
                        in_sources = true;
                    } else if line.contains("Sinks:") {
                        in_sources = false;
                    } else if line.contains("Video") {
                        break;
                    }
                    if line.contains("BlackShark") && line.contains("[vol:") {
                        if let Some(after) = line.split("[vol:").nth(1) {
                            let inside = after.split(']').next().unwrap_or("").trim();
                            if !in_sources {
                                if let Some(v_str) = inside.split_whitespace().next() {
                                    if let Ok(val) = v_str.parse::<f32>() {
                                        self.volume = Some((val * 100.0).round().clamp(0.0, 100.0) as u8);
                                        found_sink = true;
                                    }
                                }
                            } else {
                                self.mic_muted = inside.contains("MUTED");
                            }
                        }
                    }
                }
                if found_sink {
                    return;
                }
            }
        }

        // Fallback to default audio sink
        if let Ok(out) = Command::new("wpctl").args(["get-volume", "@DEFAULT_AUDIO_SINK@"]).output() {
            let s = String::from_utf8_lossy(&out.stdout);
            if let Some(vol_part) = s.strip_prefix("Volume: ") {
                if let Some(v_str) = vol_part.split_whitespace().next() {
                    if let Ok(val) = v_str.parse::<f32>() {
                        self.volume = Some((val * 100.0).round().clamp(0.0, 100.0) as u8);
                    }
                }
            }
        }
    }

    pub fn refresh(&mut self) {
        // Priority 1: OpenRazer sysfs if loaded
        if let Some((pct, is_chg)) = self.query_sysfs_fallback() {
            self.last_known_battery = Some(pct);
            self.is_online = true;
            self.battery_cache = BatteryInfo {
                percentage: Some(pct),
                is_charging: is_chg,
                status: if is_chg { "In carica".into() } else { "In uso".into() },
                supported: true,
            };
            self.query_audio_info();
            return;
        }

        // Priority 2: Direct Razer MediaTek vendor protocol on /dev/hidraw*
        if let Some((n, pid, domain)) = self.find_node() {
            self.node = Some(n);
            self.pid = pid;
            self.domain = domain;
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
                self.query_audio_info();
                return;
            }
        };

        let mut detected_online = false;

        if let Ok(mut file) = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&node)
        {
            // Retry once in case a stray media packet or brief wireless wakeup occurred
            let bat_opt = self
                .query_vendor_cmd(&mut file, CMD_BATTERY)
                .or_else(|| self.query_vendor_cmd(&mut file, CMD_BATTERY));

            if let Some(pct) = bat_opt {
                if pct <= 100 {
                    let is_charging = self
                        .query_vendor_cmd(&mut file, CMD_CHARGING)
                        .map(|v| v > 0)
                        .unwrap_or(false);

                    // pct == 0 when not charging usually means headset is off/standby on the dongle
                    if pct > 0 || is_charging {
                        self.last_known_battery = Some(pct);
                        detected_online = true;
                        let status = if is_charging { "In carica".into() } else { "In uso".into() };
                        self.battery_cache = BatteryInfo {
                            percentage: Some(pct),
                            is_charging,
                            status,
                            supported: true,
                        };
                    }
                }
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
