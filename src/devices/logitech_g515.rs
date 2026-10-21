use crate::models::BatteryInfo;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const LOGITECH_VID: u16 = 0x046D;
const G515_WIRED_PID: u16 = 0xC355;
const G515_WIRELESS_PID: u16 = 0x40B4;
const G515_RECEIVER_PID: u16 = 0xC547;

const REPORT_LONG: u8 = 0x11;
const REPORT_SHORT: u8 = 0x10;

const FEATURE_ROOT: u16 = 0x0000;
const FEATURE_PROFILE_MANAGEMENT: u16 = 0x8070;
const FEATURE_ONBOARD_PROFILES: u16 = 0x8100;
const FEATURE_RGB_EFFECTS: u16 = 0x8071;
const _FEATURE_BATTERY_STATUS: u16 = 0x1000;
const _FEATURE_UNIFIED_BATTERY: u16 = 0x1004;

pub fn hex_to_rgb(hex_code: &str) -> (u8, u8, u8) {
    let s = hex_code.trim().trim_start_matches('#');
    let s = if s.len() == 3 {
        s.chars().flat_map(|c| [c, c]).collect()
    } else {
        s.to_string()
    };
    if s.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&s[0..2], 16),
            u8::from_str_radix(&s[2..4], 16),
            u8::from_str_radix(&s[4..6], 16),
        ) {
            return (r, g, b);
        }
    }
    (0, 184, 252) // Default cyan
}

pub fn wave_direction_to_code(dir: &str) -> u8 {
    let d = dir.to_lowercase();
    if d.contains("destra a sinistra") || d.contains("right-to-left") {
        6
    } else if d.contains("centro verso esterno") || d.contains("center-out") {
        2
    } else if d.contains("esterno verso centro") || d.contains("out-to-center") {
        3
    } else if d.contains("alto verso basso") || d.contains("top-to-bottom") {
        4
    } else if d.contains("basso verso alto") || d.contains("bottom-to-top") {
        5
    } else {
        1 // Da Sinistra a Destra (left-to-right)
    }
}

pub struct LogitechG515Device {
    pub node: Option<PathBuf>,
    pub pid: u16,
    pub dev_idx: u8,
    pub features: HashMap<u16, u8>,
    pub is_online: bool,
    pub just_came_online: bool,
    pub last_known_battery: Option<u8>,
    pub battery_cache: BatteryInfo,
    sw_id: u8,
}

impl LogitechG515Device {
    pub fn new() -> Self {
        let mut dev = Self {
            node: None,
            pid: 0,
            dev_idx: 0xFF,
            features: HashMap::new(),
            is_online: false,
            just_came_online: false,
            last_known_battery: None,
            battery_cache: BatteryInfo::unknown("Inizializzazione..."),
            sw_id: 1,
        };
        dev.refresh();
        dev
    }

    pub fn is_connected(&self) -> bool {
        self.node.is_some()
    }

    pub fn connection_info(&self) -> &str {
        if !self.is_connected() {
            "Disconnessa"
        } else if self.pid == G515_WIRED_PID {
            "Cavo USB"
        } else {
            "Lightspeed Wireless 2.4G"
        }
    }

    fn find_nodes(&self) -> Vec<(PathBuf, u16, bool)> {
        let mut list = Vec::new();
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

                    if vid == LOGITECH_VID
                        && (pid == G515_WIRELESS_PID || pid == G515_WIRED_PID || pid == G515_RECEIVER_PID)
                    {
                        if let Some(parent) = entry.parent().and_then(|p| p.parent()) {
                            if let Some(name) = parent.file_name().and_then(|n| n.to_str()) {
                                let dev_node = PathBuf::from(format!("/dev/{name}"));
                                let accessible = OpenOptions::new()
                                    .read(true)
                                    .write(true)
                                    .custom_flags(libc::O_NONBLOCK)
                                    .open(&dev_node)
                                    .is_ok();
                                list.push((dev_node, pid, accessible));
                            }
                        }
                    }
                }
            }
        }

        // Prioritize accessible nodes matching G515 wireless or wired over receiver
        list.sort_by(|a, b| {
            let score_a = (if a.2 { 100 } else { 0 }) + (if a.1 != G515_RECEIVER_PID { 20 } else { 0 });
            let score_b = (if b.2 { 100 } else { 0 }) + (if b.1 != G515_RECEIVER_PID { 20 } else { 0 });
            score_b.cmp(&score_a)
        });

        list
    }

    fn open_session(&mut self) -> Option<File> {
        let nodes = self.find_nodes();
        if nodes.is_empty() {
            self.node = None;
            return None;
        }

        for (node, pid, accessible) in nodes {
            if !accessible {
                continue;
            }
            if let Ok(mut file) = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&node)
            {
                self.node = Some(node);
                self.pid = pid;

                // Priority for device index
                let candidates = if self.dev_idx == 0x01 {
                    [0x01, 0xFF]
                } else {
                    [0xFF, 0x01]
                };

                for idx in candidates {
                    self.dev_idx = idx;
                    if self
                        .feature_request(&mut file, FEATURE_ROOT as u8, 0x00, &[0x00, 0x01], Duration::from_millis(200))
                        .is_some()
                    {
                        return Some(file);
                    }
                }
            }
        }

        None
    }

    fn next_sw_id(&mut self) -> u8 {
        self.sw_id = (self.sw_id % 14) + 1;
        self.sw_id
    }

    fn feature_request(
        &mut self,
        file: &mut File,
        feat_idx: u8,
        func_idx: u8,
        params: &[u8],
        timeout: Duration,
    ) -> Option<Vec<u8>> {
        let sw_id = self.next_sw_id();
        let func_sw = ((func_idx & 0x0F) << 4) | (sw_id & 0x0F);

        let mut packet = [0u8; 20];
        packet[0] = REPORT_LONG;
        packet[1] = self.dev_idx;
        packet[2] = feat_idx;
        packet[3] = func_sw;

        let copy_len = params.len().min(16);
        packet[4..4 + copy_len].copy_from_slice(&params[..copy_len]);

        // Drain stale input
        let fd = file.as_raw_fd();
        let mut drain_buf = [0u8; 64];
        loop {
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ret = unsafe { libc::poll(&mut pfd, 1, 0) };
            if ret > 0 && (pfd.revents & libc::POLLIN) != 0 {
                let _ = file.read(&mut drain_buf);
            } else {
                break;
            }
        }

        if file.write_all(&packet).is_err() {
            return None;
        }

        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 64];

        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let timeout_ms = (remaining.as_millis() as i32).max(10);

            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ret = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
            if ret <= 0 || (pfd.revents & libc::POLLIN) == 0 {
                break;
            }

            if let Ok(n) = file.read(&mut buf) {
                if n >= 4 && (buf[0] == REPORT_SHORT || buf[0] == REPORT_LONG) {
                    let resp_feat = buf[2];
                    let resp_func_sw = buf[3];

                    if resp_feat == 0xFF && n > 4 && buf[4] == feat_idx {
                        return None;
                    }

                    if resp_feat == feat_idx && ((resp_func_sw >> 4) & 0x0F) == func_idx {
                        return Some(buf[4..n].to_vec());
                    }
                }
            }
        }

        None
    }

    fn get_feature_index(&mut self, file: &mut File, feat_id: u16) -> Option<u8> {
        if let Some(&idx) = self.features.get(&feat_id) {
            return Some(idx);
        }

        let p = [(feat_id >> 8) as u8, (feat_id & 0xFF) as u8];
        if let Some(reply) = self.feature_request(file, FEATURE_ROOT as u8, 0x00, &p, Duration::from_millis(250)) {
            if !reply.is_empty() && reply[0] > 0 {
                let idx = reply[0];
                self.features.insert(feat_id, idx);
                return Some(idx);
            }
        }

        None
    }

    fn check_sysfs_online(&self) -> Option<bool> {
        if let Ok(entries) = glob::glob("/sys/class/power_supply/hidpp_battery_*/uevent") {
            for entry in entries.flatten() {
                if let Ok(content) = fs::read_to_string(entry) {
                    let mut is_g515 = false;
                    let mut online = None;
                    for line in content.lines() {
                        if let Some((k, v)) = line.split_once('=') {
                            if k == "POWER_SUPPLY_MODEL_NAME" && v.contains("G515") {
                                is_g515 = true;
                            }
                            if k == "POWER_SUPPLY_ONLINE" {
                                online = Some(v == "1");
                            }
                        }
                    }
                    if is_g515 && online.is_some() {
                        return online;
                    }
                }
            }
        }
        None
    }

    pub fn quick_ping(&mut self) -> bool {
        let nodes = self.find_nodes();
        for (node, _, accessible) in nodes {
            if !accessible {
                continue;
            }
            if let Ok(mut file) = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&node)
            {
                let sw_id = self.next_sw_id();
                let mut packet = [0u8; 20];
                packet[0] = REPORT_LONG;
                packet[1] = self.dev_idx;
                packet[2] = 0x00; // FEATURE_ROOT
                packet[3] = 0x01 | (sw_id & 0x0F);
                packet[4] = 0x00;
                packet[5] = 0x01;

                if file.write_all(&packet).is_err() {
                    continue;
                }

                let fd = file.as_raw_fd();
                let mut pfd = libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                let ret = unsafe { libc::poll(&mut pfd, 1, 80) };
                if ret > 0 && (pfd.revents & libc::POLLIN) != 0 {
                    let mut buf = [0u8; 64];
                    if let Ok(n) = file.read(&mut buf) {
                        if n >= 4 && buf[0] == REPORT_LONG && buf[2] == 0x00 {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn query_battery(&mut self) -> BatteryInfo {
        // Priority 1: sysfs
        if let Ok(entries) = glob::glob("/sys/class/power_supply/hidpp_battery_*/uevent") {
            for entry in entries.flatten() {
                if let Ok(content) = fs::read_to_string(entry) {
                    let mut is_g515 = false;
                    let mut cap = 0u8;
                    let mut status = "In uso".to_string();
                    let mut is_chg = false;

                    for line in content.lines() {
                        if let Some((k, v)) = line.split_once('=') {
                            if k == "POWER_SUPPLY_MODEL_NAME" && v.contains("G515") {
                                is_g515 = true;
                            }
                            if k == "POWER_SUPPLY_CAPACITY" {
                                cap = v.parse::<u8>().unwrap_or(0);
                            }
                            if k == "POWER_SUPPLY_STATUS" {
                                is_chg = v.eq_ignore_ascii_case("charging");
                                status = if is_chg { "In carica".into() } else { "In uso".into() };
                            }
                        }
                    }

                    if is_g515 && cap > 0 {
                        self.last_known_battery = Some(cap);
                        return BatteryInfo {
                            percentage: Some(cap),
                            is_charging: is_chg,
                            status,
                            supported: true,
                        };
                    }
                }
            }
        }

        // Retain last known percentage
        if let Some(p) = self.last_known_battery {
            return BatteryInfo {
                percentage: Some(p),
                is_charging: false,
                status: if self.is_online { "In uso".into() } else { "Standby".into() },
                supported: true,
            };
        }

        BatteryInfo::unknown("Standby / Non rilevata")
    }

    pub fn refresh(&mut self) {
        let nodes = self.find_nodes();
        if nodes.is_empty() {
            self.node = None;
            self.is_online = false;
            self.battery_cache = BatteryInfo {
                percentage: self.last_known_battery,
                is_charging: false,
                status: "Disconnessa".into(),
                supported: true,
            };
            return;
        }

        let was_online = self.is_online;
        let sysfs_online = self.check_sysfs_online();

        let is_now_online = if sysfs_online == Some(false) {
            false
        } else {
            self.quick_ping()
        };

        self.is_online = is_now_online;

        if !was_online && is_now_online {
            eprintln!("⚡ Logitech G515 tornata ONLINE da standby/spento!");
            self.just_came_online = true;
        } else if was_online && !is_now_online {
            eprintln!("⚪ Logitech G515 passata in STANDBY / spenta.");
        }

        let mut bat = self.query_battery();
        if !self.is_online && !bat.is_charging {
            bat.status = "Standby".into();
        }
        self.battery_cache = bat;
    }

    fn claim_software_control(&mut self, file: &mut File) {
        if let Some(pm_idx) = self.get_feature_index(file, FEATURE_PROFILE_MANAGEMENT) {
            let _ = self.feature_request(file, pm_idx, 0x06, &[0x06, 0x00, 0x01, 0x00, 0x00], Duration::from_millis(150));
        }
        if let Some(op_idx) = self.get_feature_index(file, FEATURE_ONBOARD_PROFILES) {
            let _ = self.feature_request(file, op_idx, 0x01, &[0x02], Duration::from_millis(150));
        }
        if let Some(rgb_idx) = self.get_feature_index(file, FEATURE_RGB_EFFECTS) {
            let _ = self.feature_request(file, rgb_idx, 0x05, &[0x02, 0x00, 0x01, 0x00, 0x00], Duration::from_millis(150));
        }
    }

    pub fn apply_effect(
        &mut self,
        effect: &str,
        color_hex: &str,
        brightness: u8,
        speed: u8,
        direction: &str,
    ) -> bool {
        let mut file = match self.open_session() {
            Some(f) => f,
            None => return false,
        };

        self.claim_software_control(&mut file);
        let rgb_idx = match self.get_feature_index(&mut file, FEATURE_RGB_EFFECTS) {
            Some(i) => i,
            None => return false,
        };

        let eff = effect.to_lowercase();
        let (r, g, b) = hex_to_rgb(color_hex);
        let b_val = brightness.clamp(1, 100);
        let spd = speed.clamp(1, 10);

        let (effect_idx, params) = if eff == "off" || eff == "disabled" || eff == "spento" || brightness == 0 {
            (0x00u8, [0u8; 10])
        } else if eff == "static" || eff == "statico" || eff == "solid" || eff == "color" {
            let mult = b_val as f32 / 100.0;
            let r_eff = (r as f32 * mult).round() as u8;
            let g_eff = (g as f32 * mult).round() as u8;
            let b_eff = (b as f32 * mult).round() as u8;
            let mut p = [0u8; 10];
            p[0] = r_eff;
            p[1] = g_eff;
            p[2] = b_eff;
            p[3] = 0x02;
            (0x01u8, p)
        } else if eff == "breathe" || eff == "respiro" || eff == "pulse" {
            let period_ms = (8000.0 - (spd as f32 - 1.0) * (6300.0 / 9.0)) as u16;
            let mut p = [0u8; 10];
            p[0] = r;
            p[1] = g;
            p[2] = b;
            p[3] = (period_ms >> 8) as u8;
            p[4] = (period_ms & 0xFF) as u8;
            p[6] = b_val;
            (0x02u8, p)
        } else if eff == "cycle" || eff == "ciclo" || eff == "ciclo colori" || eff == "rainbow" {
            let period_ms = (12000.0 - (spd as f32 - 1.0) * (10000.0 / 9.0)) as u16;
            let mut p = [0u8; 10];
            p[1] = 0xFF;
            p[6] = (period_ms >> 8) as u8;
            p[7] = (period_ms & 0xFF) as u8;
            p[8] = b_val;
            (0x03u8, p)
        } else if eff == "wave" || eff == "onda" || eff == "colorwave" {
            let period_ms = (6000.0 - (spd as f32 - 1.0) * (5000.0 / 9.0)) as u16;
            let dir_val = wave_direction_to_code(direction);
            let mut p = [0u8; 10];
            p[1] = 0xFF;
            p[6] = (period_ms >> 8) as u8;
            p[7] = (period_ms & 0xFF) as u8;
            p[8] = b_val;
            p[9] = dir_val;
            (0x04u8, p)
        } else {
            return false;
        };

        let mut payload = [0u8; 13];
        payload[0] = 0x00; // Cluster 0
        payload[1] = effect_idx;
        payload[2..12].copy_from_slice(&params);
        payload[12] = 0x01; // RAM apply byte

        let res = self.feature_request(&mut file, rgb_idx, 0x01, &payload, Duration::from_millis(500));
        res.is_some()
    }
}
