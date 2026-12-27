use crate::config::G515Config;
use crate::devices::per_key_effects::{parse_per_key_mode, PerKeyEngine, PerKeyMode, PerKeyParams};
use crate::models::BatteryInfo;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LOGITECH_VID: u16 = 0x046D;
const G515_WIRED_PID: u16 = 0xC355;
const G515_WIRELESS_PID: u16 = 0x40B4;
const G515_RECEIVER_PID: u16 = 0xC547;

const REPORT_LONG: u8 = 0x11;
const REPORT_SHORT: u8 = 0x10;

const FEATURE_ROOT: u16 = 0x0000;
const FEATURE_PROFILE_MANAGEMENT: u16 = 0x8101;
const FEATURE_ONBOARD_PROFILES: u16 = 0x8100;
const FEATURE_RGB_EFFECTS: u16 = 0x8071;
const FEATURE_PER_KEY_LIGHTING: u16 = 0x8081;
const _FEATURE_BATTERY_STATUS: u16 = 0x1000;
const _FEATURE_UNIFIED_BATTERY: u16 = 0x1004;

// Verified G515 HID++ 2.0 software-control payloads
const PM_DISABLE_PAYLOAD: [u8; 1] = [0x05];
const SW_FIRMWARE_CONTROL_PAYLOAD: [u8; 3] = [0x01, 0x03, 0x04];

pub fn keycode_to_wire_id(code: u16) -> Option<u8> {
    match code {
        // Letters A-Z
        30 => Some(0x04 - 3), // KEY_A
        48 => Some(0x05 - 3), // KEY_B
        46 => Some(0x06 - 3), // KEY_C
        32 => Some(0x07 - 3), // KEY_D
        18 => Some(0x08 - 3), // KEY_E
        33 => Some(0x09 - 3), // KEY_F
        34 => Some(0x0A - 3), // KEY_G
        35 => Some(0x0B - 3), // KEY_H
        23 => Some(0x0C - 3), // KEY_I
        36 => Some(0x0D - 3), // KEY_J
        37 => Some(0x0E - 3), // KEY_K
        38 => Some(0x0F - 3), // KEY_L
        50 => Some(0x10 - 3), // KEY_M
        49 => Some(0x11 - 3), // KEY_N
        24 => Some(0x12 - 3), // KEY_O
        25 => Some(0x13 - 3), // KEY_P
        16 => Some(0x14 - 3), // KEY_Q
        19 => Some(0x15 - 3), // KEY_R
        31 => Some(0x16 - 3), // KEY_S
        20 => Some(0x17 - 3), // KEY_T
        22 => Some(0x18 - 3), // KEY_U
        47 => Some(0x19 - 3), // KEY_V
        17 => Some(0x1A - 3), // KEY_W
        45 => Some(0x1B - 3), // KEY_X
        21 => Some(0x1C - 3), // KEY_Y
        44 => Some(0x1D - 3), // KEY_Z

        // Numbers 1-0
        2 => Some(0x1E - 3),  // KEY_1
        3 => Some(0x1F - 3),  // KEY_2
        4 => Some(0x20 - 3),  // KEY_3
        5 => Some(0x21 - 3),  // KEY_4
        6 => Some(0x22 - 3),  // KEY_5
        7 => Some(0x23 - 3),  // KEY_6
        8 => Some(0x24 - 3),  // KEY_7
        9 => Some(0x25 - 3),  // KEY_8
        10 => Some(0x26 - 3), // KEY_9
        11 => Some(0x27 - 3), // KEY_0

        // Punctuation & Controls
        28 => Some(0x28 - 3), // KEY_ENTER
        1 => Some(0x29 - 3),  // KEY_ESC
        14 => Some(0x2A - 3), // KEY_BACKSPACE
        15 => Some(0x2B - 3), // KEY_TAB
        57 => Some(0x2C - 3), // KEY_SPACE
        12 => Some(0x2D - 3), // KEY_MINUS
        13 => Some(0x2E - 3), // KEY_EQUAL
        26 => Some(0x2F - 3), // KEY_LEFTBRACE
        27 => Some(0x30 - 3), // KEY_RIGHTBRACE
        43 => Some(0x31 - 3), // KEY_BACKSLASH
        39 => Some(0x33 - 3), // KEY_SEMICOLON
        40 => Some(0x34 - 3), // KEY_APOSTROPHE
        41 => Some(0x35 - 3), // KEY_GRAVE
        51 => Some(0x36 - 3), // KEY_COMMA
        52 => Some(0x37 - 3), // KEY_DOT
        53 => Some(0x38 - 3), // KEY_SLASH
        58 => Some(0x39 - 3), // KEY_CAPSLOCK
        86 => Some(0x64 - 3), // KEY_102ND (ISO <>)

        // Function Keys F1-F12
        59 => Some(0x3A - 3), // KEY_F1
        60 => Some(0x3B - 3), // KEY_F2
        61 => Some(0x3C - 3), // KEY_F3
        62 => Some(0x3D - 3), // KEY_F4
        63 => Some(0x3E - 3), // KEY_F5
        64 => Some(0x3F - 3), // KEY_F6
        65 => Some(0x40 - 3), // KEY_F7
        66 => Some(0x41 - 3), // KEY_F8
        67 => Some(0x42 - 3), // KEY_F9
        68 => Some(0x43 - 3), // KEY_F10
        87 => Some(0x44 - 3), // KEY_F11
        88 => Some(0x45 - 3), // KEY_F12

        // Navigation cluster
        99 => Some(0x46 - 3),  // KEY_SYSRQ / PrtSc
        70 => Some(0x47 - 3),  // KEY_SCROLLLOCK
        119 => Some(0x48 - 3), // KEY_PAUSE
        110 => Some(0x49 - 3), // KEY_INSERT
        102 => Some(0x4A - 3), // KEY_HOME
        104 => Some(0x4B - 3), // KEY_PAGEUP
        111 => Some(0x4C - 3), // KEY_DELETE
        107 => Some(0x4D - 3), // KEY_END
        109 => Some(0x4E - 3), // KEY_PAGEDOWN

        // Arrow keys
        106 => Some(0x4F - 3), // KEY_RIGHT
        105 => Some(0x50 - 3), // KEY_LEFT
        108 => Some(0x51 - 3), // KEY_DOWN
        103 => Some(0x52 - 3), // KEY_UP

        // Menu / Application key
        127 => Some(0x65 - 3), // KEY_COMPOSE -> 0x62

        // Modifiers (wire ID = MOD - 0x78)
        29 => Some(0xE0 - 0x78),  // KEY_LEFTCTRL -> 0x68
        42 => Some(0xE1 - 0x78),  // KEY_LEFTSHIFT -> 0x69
        56 => Some(0xE2 - 0x78),  // KEY_LEFTALT -> 0x6A
        125 => Some(0xE3 - 0x78), // KEY_LEFTMETA -> 0x6B
        97 => Some(0xE4 - 0x78),  // KEY_RIGHTCTRL -> 0x6C
        54 => Some(0xE5 - 0x78),  // KEY_RIGHTSHIFT -> 0x6D
        100 => Some(0xE6 - 0x78), // KEY_RIGHTALT -> 0x6E
        126 => Some(0xE7 - 0x78), // KEY_RIGHTMETA -> 0x6F

        _ => None,
    }
}

fn find_g515_hidraw_nodes() -> Vec<(PathBuf, u16, bool)> {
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

/// Find sibling Logitech hidraw nodes whose HID report descriptor starts with
/// Generic Desktop -> Keyboard (05 01 09 06). These deliver raw USB HID keypress
/// reports without requiring /dev/input/event* permissions.
fn find_keyboard_hidraw_nodes(exclude: &PathBuf) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Ok(entries) = glob::glob("/sys/class/hidraw/hidraw*/device/uevent") {
        for entry in entries.flatten() {
            let Ok(content) = fs::read_to_string(&entry) else {
                continue;
            };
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

            if vid != LOGITECH_VID
                || !(pid == G515_WIRELESS_PID || pid == G515_WIRED_PID || pid == G515_RECEIVER_PID)
            {
                continue;
            }

            let Some(dev_dir) = entry.parent() else {
                continue;
            };
            let Some(hidraw_dir) = dev_dir.parent() else {
                continue;
            };
            let Some(name) = hidraw_dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let dev_node = PathBuf::from(format!("/dev/{name}"));
            if &dev_node == exclude {
                continue;
            }

            let desc_path = dev_dir.join("report_descriptor");
            if let Ok(desc) = fs::read(&desc_path) {
                if desc.len() >= 4 && desc[0] == 0x05 && desc[1] == 0x01 && desc[2] == 0x09 && desc[3] == 0x06 {
                    list.push(dev_node);
                }
            }
        }
    }
    list
}

pub fn find_keyboard_evdev() -> Option<PathBuf> {
    // 1. Check /dev/input/by-id/ for Logitech keyboard symlink
    if let Ok(entries) = glob::glob("/dev/input/by-id/*Logitech*kbd*") {
        for entry in entries.flatten() {
            if let Ok(canon) = std::fs::canonicalize(&entry) {
                return Some(canon);
            }
            return Some(entry);
        }
    }

    // 2. Check /sys/class/input/event*/device/name
    if let Ok(entries) = glob::glob("/sys/class/input/event*/device/name") {
        for entry in entries.flatten() {
            if let Ok(name) = std::fs::read_to_string(&entry) {
                if name.contains("G515") || (name.contains("Logitech") && name.contains("Receiver")) {
                    if let Some(event_dir) = entry.parent().and_then(|p| p.parent()) {
                        if let Some(ev_name) = event_dir.file_name().and_then(|n| n.to_str()) {
                            let p = PathBuf::from(format!("/dev/input/{ev_name}"));
                            if p.exists() {
                                return Some(p);
                            }
                        }
                    }
                }
            }
        }
    }

    None
}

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
    if d.contains("destra a sinistra") || d.contains("right-to-left") || d == "left" {
        6
    } else if d.contains("centro all'esterno")
        || d.contains("centro verso esterno")
        || d.contains("center-out")
    {
        3
    } else if d.contains("esterno al centro")
        || d.contains("esterno verso centro")
        || d.contains("center-in")
        || d.contains("out-to-center")
    {
        8
    } else if d.contains("alto al basso")
        || d.contains("alto verso basso")
        || d.contains("top-to-bottom")
        || d == "down"
    {
        2
    } else if d.contains("basso all'alto")
        || d.contains("basso verso alto")
        || d.contains("bottom-to-top")
        || d == "up"
    {
        7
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
    ping_misses: u8,
    firmware_effect_active: bool,
    reactive_stop: Arc<AtomicBool>,
    reactive_handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for LogitechG515Device {
    fn drop(&mut self) {
        self.stop_reactive();
    }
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
            ping_misses: 0,
            firmware_effect_active: false,
            reactive_stop: Arc::new(AtomicBool::new(false)),
            reactive_handle: None,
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
        find_g515_hidraw_nodes()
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

                    // HID++ 2.0 Error reply: [0x11, dev, 0xFF, feat_idx, func_sw, err_code]
                    if resp_feat == 0xFF && n >= 5 && buf[3] == feat_idx && buf[4] == func_sw {
                        return None;
                    }

                    // Match exact feature, function, AND sw_id so unsolicited events (sw_id=0) never collide
                    if resp_feat == feat_idx && resp_func_sw == func_sw {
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
                let fd = file.as_raw_fd();
                // Drain stale packets before pinging
                let mut drain_buf = [0u8; 64];
                loop {
                    let mut pfd = libc::pollfd {
                        fd,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    if unsafe { libc::poll(&mut pfd, 1, 0) } > 0 && (pfd.revents & libc::POLLIN) != 0 {
                        let _ = file.read(&mut drain_buf);
                    } else {
                        break;
                    }
                }

                // Retry once with 220ms deadline to avoid false Standby flaps on wireless traffic
                for _attempt in 0..2 {
                    // Use a dedicated sw_id (1..12, avoiding 0x0D used by reactive thread)
                    let sw_id = ((self.next_sw_id() - 1) % 11) + 1;
                    let mut packet = [0u8; 20];
                    packet[0] = REPORT_LONG;
                    packet[1] = self.dev_idx;
                    packet[2] = 0x00; // FEATURE_ROOT
                    packet[3] = sw_id & 0x0F; // func 0 (getFeature) | sw_id
                    packet[4] = 0x00;
                    packet[5] = 0x01;

                    if file.write_all(&packet).is_err() {
                        break;
                    }

                    // Loop until deadline, skipping unrelated keyboard/per-key reports
                    let deadline = Instant::now() + Duration::from_millis(220);
                    let mut buf = [0u8; 64];
                    while Instant::now() < deadline {
                        let rem_ms = deadline
                            .saturating_duration_since(Instant::now())
                            .as_millis()
                            .clamp(10, 220) as i32;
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
                            if n >= 4
                                && (buf[0] == REPORT_LONG || buf[0] == REPORT_SHORT)
                                && buf[2] == 0x00
                                && (buf[3] & 0x0F) == sw_id
                            {
                                self.node = Some(node);
                                self.pid = pid;
                                return true;
                            }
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

        if self.node.is_none() {
            if let Some((n, p, true)) = nodes.first() {
                self.node = Some(n.clone());
                self.pid = *p;
            }
        }

        let was_online = self.is_online;
        let sysfs_online = self.check_sysfs_online();

        let is_now_online = if sysfs_online == Some(false) {
            self.ping_misses = 0;
            false
        } else if sysfs_online == Some(true) && self.reactive_handle.is_some() {
            // Avoid opening a competing hidraw fd while the reactive engine is actively streaming
            self.ping_misses = 0;
            true
        } else if self.quick_ping() {
            self.ping_misses = 0;
            true
        } else {
            self.ping_misses = self.ping_misses.saturating_add(1);
            // Tolerate 1 transient miss if kernel sysfs still reports the radio link online
            was_online && sysfs_online == Some(true) && self.ping_misses == 1
        };

        self.is_online = is_now_online;

        if !was_online && is_now_online {
            eprintln!("⚡ Logitech G515 tornata ONLINE da standby/spento!");
            self.just_came_online = true;
        } else if was_online && !is_now_online {
            eprintln!("⚪ Logitech G515 passata in STANDBY / spenta.");
        } else if is_now_online
            && self.reactive_handle.is_none()
            && self.firmware_effect_active
            && self.check_firmware_sw_control() == Some(false)
        {
            // Keyboard reverted to onboard profile (e.g. after idle dim/wake): re-apply immediately!
            eprintln!("⚡ G515 tornata in profilo onboard: ripristino effetto software...");
            self.just_came_online = true;
        }

        let mut bat = self.query_battery();
        if !self.is_online && !bat.is_charging {
            bat.status = "Standby".into();
        }
        self.battery_cache = bat;
    }

    /// Query 0x8071 fn 5 [00 00 00] (getControl) to verify software firmware-effect mode (0x04) is still active.
    fn check_firmware_sw_control(&mut self) -> Option<bool> {
        let node = self.node.clone()?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&node)
            .ok()?;
        let rgb_idx = self.get_feature_index(&mut file, FEATURE_RGB_EFFECTS)?;
        let reply = self.feature_request(&mut file, rgb_idx, 0x05, &[0x00, 0x00, 0x00], Duration::from_millis(200))?;
        if reply.len() >= 3 {
            // reply[0..3] = [0x00, cluster_mask (0x03), mode (0x04 = SW firmware effect)]
            return Some(reply[2] == 0x04);
        }
        None
    }

    fn claim_software_control(&mut self, file: &mut File) {
        // 1. Disable onboard profile override (0x8101 ProfileManagement fn 6, payload [0x05])
        if let Some(pm_idx) = self.get_feature_index(file, FEATURE_PROFILE_MANAGEMENT) {
            let _ = self.feature_request(file, pm_idx, 0x06, &PM_DISABLE_PAYLOAD, Duration::from_millis(250));
        }
        // 2. Fallback for older Logitech models exposing 0x8100 OnboardProfiles
        if let Some(op_idx) = self.get_feature_index(file, FEATURE_ONBOARD_PROFILES) {
            let _ = self.feature_request(file, op_idx, 0x01, &[0x02], Duration::from_millis(200));
        }
        // 3. Switch 0x8071 RGBEffects cleanly into SW firmware-effect control ([0x01, 0x03, 0x04])
        if let Some(rgb_idx) = self.get_feature_index(file, FEATURE_RGB_EFFECTS) {
            let _ = self.feature_request(
                file,
                rgb_idx,
                0x05,
                &SW_FIRMWARE_CONTROL_PAYLOAD,
                Duration::from_millis(250),
            );
        }
    }

    pub fn stop_reactive(&mut self) {
        self.reactive_stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.reactive_handle.take() {
            let _ = h.join();
        }
        self.reactive_stop = Arc::new(AtomicBool::new(false));
    }

    pub fn start_per_key(&mut self, cfg: &G515Config, mode: PerKeyMode) -> bool {
        self.stop_reactive();

        // Ensure we have a valid HID++ node and device index
        if self.node.is_none() {
            let nodes = self.find_nodes();
            if let Some((n, p, true)) = nodes.into_iter().find(|n| n.2) {
                self.node = Some(n);
                self.pid = p;
            } else {
                return false;
            }
        }

        let node = match &self.node {
            Some(n) => n.clone(),
            None => return false,
        };

        let dev_idx = if self.pid == G515_WIRED_PID { 0x01 } else { 0xFF };
        self.dev_idx = dev_idx;

        let params = PerKeyParams {
            mode,
            base_rgb_raw: hex_to_rgb(&cfg.color),
            react_rgb_raw: hex_to_rgb(&cfg.reactive_color),
            hold_ms: cfg.reactive_duration_ms.clamp(0, 10000),
            fade_in_ms: cfg.reactive_fade_in_ms.clamp(0, 3000),
            fade_out_ms: cfg.reactive_fade_out_ms.clamp(0, 5000),
            base_brightness: cfg.brightness.min(100),
            react_brightness: cfg.reactive_brightness.clamp(1, 100),
            speed: cfg.speed.clamp(1, 10),
        };
        let stop_flag = Arc::clone(&self.reactive_stop);

        let handle = std::thread::Builder::new()
            .name("g515-perkey".into())
            .spawn(move || {
                run_per_key_loop(node, dev_idx, params, stop_flag);
            });

        match handle {
            Ok(h) => {
                self.firmware_effect_active = false;
                self.reactive_handle = Some(h);
                true
            }
            Err(_) => false,
        }
    }

    pub fn apply_config(&mut self, cfg: &G515Config) -> bool {
        let eff = cfg.effect.to_lowercase();
        let is_off = eff == "off" || eff == "disabled" || eff == "spento";

        if !is_off {
            if let Some(mode) = parse_per_key_mode(&eff) {
                // Allow base brightness = 0 (dark background) as long as reactive brightness > 0!
                if cfg.brightness == 0 && cfg.reactive_brightness == 0 {
                    return self.apply_off();
                }
                return self.start_per_key(cfg, mode);
            }
        }

        self.apply_firmware_effect(
            &eff,
            &cfg.color,
            cfg.brightness,
            cfg.speed,
            &cfg.direction,
        )
    }

    pub fn apply_off(&mut self) -> bool {
        self.apply_firmware_effect("off", "#000000", 0, 5, "left-to-right")
    }

    fn apply_firmware_effect(
        &mut self,
        eff: &str,
        color_hex: &str,
        brightness: u8,
        speed: u8,
        direction: &str,
    ) -> bool {
        self.stop_reactive();

        let is_off = eff == "off" || eff == "disabled" || eff == "spento" || brightness == 0;

        let mut file = match self.open_session() {
            Some(f) => f,
            None => return false,
        };

        self.claim_software_control(&mut file);
        let rgb_idx = match self.get_feature_index(&mut file, FEATURE_RGB_EFFECTS) {
            Some(i) => i,
            None => return false,
        };

        let (r, g, b) = hex_to_rgb(color_hex);
        let b_val = brightness.clamp(1, 100);
        let spd = speed.clamp(1, 10);

        let (effect_idx, params) = if is_off {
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

        let res = self
            .feature_request(&mut file, rgb_idx, 0x01, &payload, Duration::from_millis(500))
            .or_else(|| {
                // Retry once after re-claiming software control (e.g. immediately after exiting per-key mode)
                self.claim_software_control(&mut file);
                self.feature_request(&mut file, rgb_idx, 0x01, &payload, Duration::from_millis(500))
            });
        if res.is_some() {
            self.firmware_effect_active = true;
            self.is_online = true;
            true
        } else {
            false
        }
    }
}

fn write_hidpp(file: &mut File, data: &[u8]) -> std::io::Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    let frame_len = if data[0] == REPORT_SHORT { 7 } else { 20 };
    let mut frame = [0u8; 20];
    let copy_len = data.len().min(frame_len);
    frame[..copy_len].copy_from_slice(&data[..copy_len]);

    for _ in 0..3 {
        match file.write_all(&frame[..frame_len]) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::Interrupted => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(e) => return Err(e),
        }
    }
    file.write_all(&frame[..frame_len])
}

fn query_feature_idx(file: &mut File, dev_idx: u8, feat_id: u16) -> Option<u8> {
    let sw_id = 0x0E;
    let mut pkt = [0u8; 20];
    pkt[0] = REPORT_LONG;
    pkt[1] = dev_idx;
    pkt[2] = 0x00; // FEATURE_ROOT
    pkt[3] = sw_id; // func 0 | sw_id
    pkt[4] = (feat_id >> 8) as u8;
    pkt[5] = (feat_id & 0xFF) as u8;

    let fd = file.as_raw_fd();
    let mut drain = [0u8; 64];
    while unsafe {
        let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        libc::poll(&mut pfd, 1, 0) > 0 && (pfd.revents & libc::POLLIN) != 0
    } {
        let _ = file.read(&mut drain);
    }

    if write_hidpp(file, &pkt).is_err() {
        return None;
    }

    let deadline = Instant::now() + Duration::from_millis(250);
    let mut buf = [0u8; 64];
    while Instant::now() < deadline {
        let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let ret = unsafe { libc::poll(&mut pfd, 1, 50) };
        if ret > 0 && (pfd.revents & libc::POLLIN) != 0 {
            if let Ok(n) = file.read(&mut buf) {
                if n >= 5 && (buf[0] == REPORT_LONG || buf[0] == REPORT_SHORT) && buf[2] == 0x00 && (buf[3] & 0x0F) == sw_id {
                    let idx = buf[4];
                    if idx != 0 {
                        return Some(idx);
                    }
                }
            }
        }
    }
    None
}

/// Check if a wire LED ID is a valid addressable key on the G515 TKL.
fn is_valid_key_led(wid: u8) -> bool {
    (0x01..=0x4F).contains(&wid) || (0x61..=0x6F).contains(&wid)
}

/// Parse a raw USB HID keyboard report (17-byte NKRO, 9-byte 6KRO, or 8-byte boot 6KRO)
/// into a 128-entry pressed-key table indexed by Logitech 0x8081 wire LED ID.
fn parse_hid_keyboard_report(buf: &[u8], n: usize) -> Option<[bool; 128]> {
    if n == 0 {
        return None;
    }
    let mut pressed = [false; 128];

    if buf[0] == 0x01 && n >= 16 {
        // 17-byte Logitech NKRO report:
        // byte 1: modifier bitmap (0xE0..=0xE7 -> wire IDs 0x68..=0x6F)
        // bytes 2..16: 112-bit key bitmap (HID usages 0x04..=0x73 -> wire IDs 0x01..=0x70)
        let mods = buf[1];
        for i in 0..8u8 {
            if (mods & (1 << i)) != 0 {
                pressed[(0x68 + i) as usize] = true;
            }
        }
        for j in 0..112usize {
            let byte_val = buf[2 + (j / 8)];
            if (byte_val & (1 << (j % 8))) != 0 {
                let wid = (j + 1) as u8;
                if is_valid_key_led(wid) {
                    pressed[wid as usize] = true;
                }
            }
        }
        Some(pressed)
    } else if buf[0] == 0x01 && n == 9 {
        // 9-byte 6KRO report with Report ID 0x01
        let mods = buf[1];
        for i in 0..8u8 {
            if (mods & (1 << i)) != 0 {
                pressed[(0x68 + i) as usize] = true;
            }
        }
        for &usage in &buf[3..9] {
            if (0x04..=0x73).contains(&usage) {
                let wid = usage - 3;
                if is_valid_key_led(wid) {
                    pressed[wid as usize] = true;
                }
            }
        }
        Some(pressed)
    } else if n == 8 && buf[0] != REPORT_SHORT && buf[0] != REPORT_LONG && buf[1] == 0x00 {
        // 8-byte boot 6KRO report without Report ID (e.g., wired USB if00)
        let mods = buf[0];
        for i in 0..8u8 {
            if (mods & (1 << i)) != 0 {
                pressed[(0x68 + i) as usize] = true;
            }
        }
        for &usage in &buf[2..8] {
            if (0x04..=0x73).contains(&usage) {
                let wid = usage - 3;
                if is_valid_key_led(wid) {
                    pressed[wid as usize] = true;
                }
            }
        }
        Some(pressed)
    } else {
        None
    }
}

fn init_per_key_board(
    hid_file: &mut File,
    dev_idx: u8,
    idx8101: Option<u8>,
    idx8071: u8,
    idx8081: u8,
    sw_id: u8,
    base_rgb: (u8, u8, u8),
    last_sent: &mut [Option<(u8, u8, u8)>; 256],
) -> std::io::Result<()> {
    // Disable onboard profile override (0x8101 ProfileManagement fn 6, payload [0x05])
    if let Some(pm_idx) = idx8101 {
        let mut pm_pkt = [0u8; 20];
        pm_pkt[0] = REPORT_LONG;
        pm_pkt[1] = dev_idx;
        pm_pkt[2] = pm_idx;
        pm_pkt[3] = (6 << 4) | sw_id;
        pm_pkt[4] = PM_DISABLE_PAYLOAD[0];
        let _ = write_hidpp(hid_file, &pm_pkt);
        std::thread::sleep(Duration::from_millis(5));
    }

    // Verified G HUB 0x8071 software-control handshake (exact 7-byte / 20-byte framing)
    let handshake: [&[u8]; 7] = [
        &[0x10, dev_idx, idx8071, (3 << 4) | sw_id, 0x00, 0x00, 0x20],
        &[0x10, dev_idx, idx8071, (5 << 4) | sw_id, 0x00, 0x00, 0x00],
        &[0x10, dev_idx, idx8071, (5 << 4) | sw_id, 0x01, 0x03, 0x07],
        &[0x11, dev_idx, idx8071, (7 << 4) | sw_id, 0x01, 0x00, 0x00, 0x00, 0x3c, 0x01, 0x2c, 0x00],
        &[0x11, dev_idx, idx8071, (7 << 4) | sw_id, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x5a, 0x00],
        &[0x10, dev_idx, idx8071, (5 << 4) | sw_id, 0x01, 0x03, 0x05],
        &[0x10, dev_idx, idx8071, (3 << 4) | sw_id, 0x00, 0x00, 0x01],
    ];
    for pkt in handshake {
        write_hidpp(hid_file, pkt)?;
        std::thread::sleep(Duration::from_millis(5));
    }

    // Paint all main keys + ISO + modifiers (0x01..=0x6F) via 0x8081 fn 5 (setRange)
    let mut pkt = [0u8; 20];
    pkt[0] = REPORT_LONG;
    pkt[1] = dev_idx;
    pkt[2] = idx8081;
    pkt[3] = (5 << 4) | sw_id;
    pkt[4] = 0x01;
    pkt[5] = 0x6F;
    pkt[6] = base_rgb.0;
    pkt[7] = base_rgb.1;
    pkt[8] = base_rgb.2;
    write_hidpp(hid_file, &pkt)?;

    // Paint extra G515 TKL LED (0xFE) via 0x8081 fn 1 (setIndividual)
    let mut pkt_extra = [0u8; 20];
    pkt_extra[0] = REPORT_LONG;
    pkt_extra[1] = dev_idx;
    pkt_extra[2] = idx8081;
    pkt_extra[3] = (1 << 4) | sw_id;
    pkt_extra[4] = 0xFE;
    pkt_extra[5] = base_rgb.0;
    pkt_extra[6] = base_rgb.1;
    pkt_extra[7] = base_rgb.2;
    write_hidpp(hid_file, &pkt_extra)?;

    // Commit frame via 0x8081 fn 7
    let mut pkt_commit = [0u8; 20];
    pkt_commit[0] = REPORT_LONG;
    pkt_commit[1] = dev_idx;
    pkt_commit[2] = idx8081;
    pkt_commit[3] = (7 << 4) | sw_id;
    write_hidpp(hid_file, &pkt_commit)?;

    for wid in 0x01..=0x6F {
        last_sent[wid] = Some(base_rgb);
    }
    last_sent[0xFE] = Some(base_rgb);
    Ok(())
}

fn run_per_key_loop(
    initial_node: PathBuf,
    initial_dev_idx: u8,
    params: PerKeyParams,
    stop_flag: Arc<AtomicBool>,
) {
    let mut cur_node = initial_node;
    let mut dev_idx = initial_dev_idx;
    let sw_id = 0x0Du8;

    // Outer lifecycle loop: automatically reconnects if the keyboard sleeps/disconnects
    while !stop_flag.load(Ordering::SeqCst) {
        let mut hid_file = match OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&cur_node)
        {
            Ok(f) => f,
            Err(_) => {
                // Re-discover G515 hidraw node
                let nodes = find_g515_hidraw_nodes();
                if let Some((n, p, true)) = nodes.into_iter().find(|n| n.2) {
                    cur_node = n;
                    dev_idx = if p == G515_WIRED_PID { 0x01 } else { 0xFF };
                } else {
                    std::thread::sleep(Duration::from_millis(500));
                }
                continue;
            }
        };

        let idx8071 = match query_feature_idx(&mut hid_file, dev_idx, FEATURE_RGB_EFFECTS).or_else(|| {
            let alt = if dev_idx == 0xFF { 0x01 } else { 0xFF };
            let res = query_feature_idx(&mut hid_file, alt, FEATURE_RGB_EFFECTS);
            if res.is_some() {
                dev_idx = alt;
            }
            res
        }) {
            Some(i) => i,
            None => {
                // Keyboard is currently asleep/standby: wait and retry until it wakes up
                std::thread::sleep(Duration::from_millis(800));
                continue;
            }
        };
        let idx8081 = match query_feature_idx(&mut hid_file, dev_idx, FEATURE_PER_KEY_LIGHTING) {
            Some(i) => i,
            None => {
                std::thread::sleep(Duration::from_millis(800));
                continue;
            }
        };
        let idx8101 = query_feature_idx(&mut hid_file, dev_idx, FEATURE_PROFILE_MANAGEMENT);

        let mut engine = PerKeyEngine::new(&params);
        let mut last_sent: [Option<(u8, u8, u8)>; 256] = [None; 256];
        if let Err(e) = init_per_key_board(
            &mut hid_file,
            dev_idx,
            idx8101,
            idx8071,
            idx8081,
            sw_id,
            engine.base_rgb,
            &mut last_sent,
        ) {
            eprintln!("⚠️ [Gear Manager] Init per-key G515 fallito ({e}), riprovo...");
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }

        // Open sibling Logitech keyboard hidraw interfaces (e.g. hidraw6 wireless / if00 wired)
        let mut kbd_hid_files: Vec<(File, [bool; 128])> = Vec::new();
        for kpath in find_keyboard_hidraw_nodes(&cur_node) {
            if let Ok(f) = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&kpath)
            {
                kbd_hid_files.push((f, [false; 128]));
            }
        }

        // Optionally open evdev node as an extra fallback if readable
        let mut ev_file: Option<(File, [bool; 128])> = find_keyboard_evdev().and_then(|p| {
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&p)
                .ok()
                .map(|f| (f, [false; 128]))
        });

        // Hardware 0x8081 commit cadence on G515 Lightspeed is 25 Hz max (40ms).
        // Pacing commits at >= 42ms guarantees 100% commit ACK with zero ERR_08 (BUSY).
        const FRAME_INTERVAL_MS: u64 = 42;

        let mut primary_hid_pressed = [false; 128];
        let mut union_pressed = [false; 128];
        let mut init_time = Instant::now();
        let mut last_activity = Instant::now();
        let mut last_commit = Instant::now() - Duration::from_millis(FRAME_INTERVAL_MS);
        let mut pending_commit = false;
        let mut write_fails = 0u32;
        let mut needs_reinit = false;

        eprintln!(
            "✨ [Gear Manager] Motore Per-Key G515 attivo (mode={:?}, hidraw={cur_node:?}, sibling_kbd={}, evdev={}, fade_in={}ms, hold={}ms, fade_out={}ms, fps=24)",
            params.mode,
            kbd_hid_files.len(),
            ev_file.is_some(),
            engine.fade_in_ms,
            engine.hold_ms,
            engine.fade_out_ms
        );

        while !stop_flag.load(Ordering::SeqCst) {
            // Build pollfd array: [0] = hid_file, [1..1+k] = sibling keyboard hidraws, [last] = optional evdev
            let mut pfds: Vec<libc::pollfd> = Vec::with_capacity(2 + kbd_hid_files.len());
            pfds.push(libc::pollfd {
                fd: hid_file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
            for (kf, _) in &kbd_hid_files {
                pfds.push(libc::pollfd {
                    fd: kf.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
            if let Some((ref ef, _)) = ev_file {
                pfds.push(libc::pollfd {
                    fd: ef.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
            }

            let has_animating = pending_commit || engine.is_animating();
            let poll_timeout = if has_animating {
                let elapsed_ms = last_commit.elapsed().as_millis() as u64;
                FRAME_INTERVAL_MS.saturating_sub(elapsed_ms).clamp(2, FRAME_INTERVAL_MS) as i32
            } else {
                100
            };

            let ret = unsafe { libc::poll(pfds.as_mut_ptr(), pfds.len() as libc::nfds_t, poll_timeout) };

            let mut any_input_event = false;
            let mut hid_disconnected = false;

            if ret > 0 {
                // 1. Check primary hid_file (Report ID 0x01 keypresses + HID++ replies/events)
                if (pfds[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
                    hid_disconnected = true;
                } else if (pfds[0].revents & libc::POLLIN) != 0 {
                    let mut buf = [0u8; 64];
                    loop {
                        match hid_file.read(&mut buf) {
                            Ok(n) if n > 0 => {
                                if let Some(new_state) = parse_hid_keyboard_report(&buf, n) {
                                    // Immediately process transitions so ultra-fast taps aren't lost
                                    let now_ev = Instant::now();
                                    for wid in 1..128usize {
                                        if new_state[wid] && !primary_hid_pressed[wid] {
                                            if !union_pressed[wid] {
                                                engine.on_key_press(wid as u8, now_ev);
                                            }
                                            any_input_event = true;
                                        }
                                    }
                                    primary_hid_pressed = new_state;
                                    update_union_and_releases(
                                        &primary_hid_pressed,
                                        &kbd_hid_files,
                                        &ev_file,
                                        &mut union_pressed,
                                        &mut engine,
                                        now_ev,
                                    );
                                } else if n >= 4 && (buf[0] == REPORT_LONG || buf[0] == REPORT_SHORT) {
                                    // Unsolicited 0x8071 notification (sw_id == 0) may indicate wake from sleep/dim
                                    if buf[2] == idx8071
                                        && (buf[3] & 0x0F) == 0x00
                                        && init_time.elapsed() > Duration::from_secs(4)
                                    {
                                        needs_reinit = true;
                                    }
                                }
                            }
                            Ok(_) => break,
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                            Err(_) => {
                                hid_disconnected = true;
                                break;
                            }
                        }
                    }
                }

                // 2. Check sibling keyboard hidraw nodes (e.g. hidraw6 wireless / if00 wired)
                for i in 0..kbd_hid_files.len() {
                    let rev = pfds[1 + i].revents;
                    if (rev & libc::POLLIN) != 0 {
                        let mut buf = [0u8; 64];
                        loop {
                            let read_res = kbd_hid_files[i].0.read(&mut buf);
                            match read_res {
                                Ok(n) if n > 0 => {
                                    if let Some(new_state) = parse_hid_keyboard_report(&buf, n) {
                                        let now_ev = Instant::now();
                                        for wid in 1..128usize {
                                            if new_state[wid] && !kbd_hid_files[i].1[wid] {
                                                if !union_pressed[wid] {
                                                    engine.on_key_press(wid as u8, now_ev);
                                                }
                                                any_input_event = true;
                                            }
                                        }
                                        kbd_hid_files[i].1 = new_state;
                                        update_union_and_releases(
                                            &primary_hid_pressed,
                                            &kbd_hid_files,
                                            &ev_file,
                                            &mut union_pressed,
                                            &mut engine,
                                            now_ev,
                                        );
                                    }
                                }
                                Ok(_) => break,
                                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                                Err(_) => break,
                            }
                        }
                    }
                }

                // 3. Check optional evdev node
                if let Some((ref mut ef, ref mut ev_pressed)) = ev_file {
                    let rev = pfds[1 + kbd_hid_files.len()].revents;
                    if (rev & libc::POLLIN) != 0 {
                        let mut buf = [0u8; 24 * 32];
                        loop {
                            match ef.read(&mut buf) {
                                Ok(n) if n >= 24 => {
                                    let now_ev = Instant::now();
                                    let mut off = 0;
                                    while off + 24 <= n {
                                        let type_ = u16::from_ne_bytes([buf[off + 16], buf[off + 17]]);
                                        let code = u16::from_ne_bytes([buf[off + 18], buf[off + 19]]);
                                        let value = i32::from_ne_bytes([
                                            buf[off + 20],
                                            buf[off + 21],
                                            buf[off + 22],
                                            buf[off + 23],
                                        ]);
                                        if type_ == 1 {
                                            if let Some(wid) = keycode_to_wire_id(code) {
                                                let idx = wid as usize;
                                                if idx < 128 {
                                                    if value == 1 {
                                                        if !ev_pressed[idx] && !union_pressed[idx] {
                                                            engine.on_key_press(wid, now_ev);
                                                        }
                                                        ev_pressed[idx] = true;
                                                        any_input_event = true;
                                                    } else if value == 0 {
                                                        ev_pressed[idx] = false;
                                                    }
                                                }
                                            }
                                        }
                                        off += 24;
                                    }
                                }
                                Ok(_) => break,
                                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                                Err(_) => break,
                            }
                        }
                    }
                }
            }

            if hid_disconnected {
                eprintln!("⚠️ [Gear Manager] Disconnessione hidraw in modalità Per-Key, riconnessione...");
                break;
            }

            let now = Instant::now();
            update_union_and_releases(
                &primary_hid_pressed,
                &kbd_hid_files,
                &ev_file,
                &mut union_pressed,
                &mut engine,
                now,
            );

            // If keyboard was idle >= 55s and a keypress just arrived, re-assert host control & base color
            // in case the keyboard dimmed/slept and reverted to onboard lighting.
            if any_input_event && last_activity.elapsed() >= Duration::from_secs(55) {
                needs_reinit = true;
            }
            if any_input_event {
                last_activity = now;
            }

            if needs_reinit {
                needs_reinit = false;
                if init_per_key_board(
                    &mut hid_file,
                    dev_idx,
                    idx8101,
                    idx8071,
                    idx8081,
                    sw_id,
                    engine.base_rgb,
                    &mut last_sent,
                )
                .is_ok()
                {
                    init_time = Instant::now();
                    last_commit = Instant::now();
                    pending_commit = false;
                } else {
                    break;
                }
            }

            // Strictly respect the G515's 42ms hardware commit cadence so commits NEVER hit ERR_08 (BUSY)
            if last_commit.elapsed() < Duration::from_millis(FRAME_INTERVAL_MS) {
                continue;
            }

            let (updates, finished_keys) = engine.compute_frame(now, &last_sent);

            if !updates.is_empty() || pending_commit {
                let mut io_err = false;
                for chunk in updates.chunks(4) {
                    let mut p = [0u8; 20];
                    p[0] = REPORT_LONG;
                    p[1] = dev_idx;
                    p[2] = idx8081;
                    p[3] = (1 << 4) | sw_id;
                    let mut p_off = 4;
                    for &(wid, (r, g, b)) in chunk {
                        p[p_off] = wid;
                        p[p_off + 1] = r;
                        p[p_off + 2] = g;
                        p[p_off + 3] = b;
                        p_off += 4;
                    }
                    match send_8081_and_ack(
                        &mut hid_file,
                        &p,
                        idx8081,
                        &mut primary_hid_pressed,
                        &kbd_hid_files,
                        &ev_file,
                        &mut union_pressed,
                        &mut engine,
                    ) {
                        Ok(_) => {}
                        Err(_) => {
                            io_err = true;
                            break;
                        }
                    }
                }

                let mut commit_ok = false;
                if !io_err {
                    let mut p_commit = [0u8; 20];
                    p_commit[0] = REPORT_LONG;
                    p_commit[1] = dev_idx;
                    p_commit[2] = idx8081;
                    p_commit[3] = (7 << 4) | sw_id;
                    match send_8081_and_ack(
                        &mut hid_file,
                        &p_commit,
                        idx8081,
                        &mut primary_hid_pressed,
                        &kbd_hid_files,
                        &ev_file,
                        &mut union_pressed,
                        &mut engine,
                    ) {
                        Ok(ok) => commit_ok = ok,
                        Err(_) => io_err = true,
                    }
                    last_commit = Instant::now();
                }

                if io_err {
                    write_fails += 1;
                    pending_commit = true;
                    if write_fails >= 3 {
                        eprintln!("⚠️ [Gear Manager] Errori scrittura hidraw in Per-Key, riconnessione...");
                        break;
                    }
                } else if commit_ok {
                    write_fails = 0;
                    pending_commit = false;
                    for &(wid, rgb) in &updates {
                        last_sent[wid as usize] = Some(rgb);
                    }
                    engine.commit_finished(&finished_keys);
                } else {
                    // Keyboard returned ERR_08 (BUSY) or timed out: retry cleanly on next 42ms tick
                    // without marking last_sent or removing finished keys so no LED ever sticks!
                    pending_commit = true;
                }
            } else {
                engine.commit_finished(&finished_keys);
            }
        }

        if !stop_flag.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

fn send_8081_and_ack(
    hid_file: &mut File,
    pkt: &[u8; 20],
    idx8081: u8,
    primary_hid_pressed: &mut [bool; 128],
    kbd_hid_files: &[(File, [bool; 128])],
    ev_file: &Option<(File, [bool; 128])>,
    union_pressed: &mut [bool; 128],
    engine: &mut PerKeyEngine,
) -> std::io::Result<bool> {
    write_hidpp(hid_file, pkt)?;

    let fd = hid_file.as_raw_fd();
    let expected_fn_sw = pkt[3];
    let deadline = Instant::now() + Duration::from_millis(20);
    let mut buf = [0u8; 64];

    while Instant::now() < deadline {
        let rem_ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .clamp(1, 20) as i32;
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ret = unsafe { libc::poll(&mut pfd, 1, rem_ms) };
        if ret <= 0 || (pfd.revents & libc::POLLIN) == 0 {
            break;
        }
        match hid_file.read(&mut buf) {
            Ok(n) if n > 0 => {
                if let Some(new_state) = parse_hid_keyboard_report(&buf, n) {
                    // Never drop keypresses arriving during the ~3ms HID++ ACK wait
                    let now_ev = Instant::now();
                    for wid in 1..128usize {
                        if new_state[wid] && !primary_hid_pressed[wid] && !union_pressed[wid] {
                            engine.on_key_press(wid as u8, now_ev);
                        }
                    }
                    *primary_hid_pressed = new_state;
                    update_union_and_releases(
                        primary_hid_pressed,
                        kbd_hid_files,
                        ev_file,
                        union_pressed,
                        engine,
                        now_ev,
                    );
                } else if n >= 5 && (buf[0] == REPORT_LONG || buf[0] == REPORT_SHORT) {
                    // HID++ 2.0 Error reply: [0x11, dev, 0xFF, feat_idx, func_sw, err_code]
                    if buf[2] == 0xFF && buf[3] == idx8081 && buf[4] == expected_fn_sw {
                        return Ok(false);
                    }
                    // Matching OK reply: [0x11, dev, feat_idx, func_sw, ...]
                    if buf[2] == idx8081 && buf[3] == expected_fn_sw {
                        return Ok(true);
                    }
                }
            }
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }

    Ok(false)
}

fn update_union_and_releases(
    primary: &[bool; 128],
    siblings: &[(File, [bool; 128])],
    ev: &Option<(File, [bool; 128])>,
    union_pressed: &mut [bool; 128],
    engine: &mut PerKeyEngine,
    now: Instant,
) {
    for wid in 1..128usize {
        let mut is_down = primary[wid];
        if !is_down {
            for (_, st) in siblings {
                if st[wid] {
                    is_down = true;
                    break;
                }
            }
        }
        if !is_down {
            if let Some((_, ref ev_st)) = ev {
                if ev_st[wid] {
                    is_down = true;
                }
            }
        }

        if is_down && !union_pressed[wid] {
            engine.on_key_press(wid as u8, now);
        } else if !is_down && union_pressed[wid] {
            engine.on_key_release(wid as u8, now);
        }
        union_pressed[wid] = is_down;
    }
}
