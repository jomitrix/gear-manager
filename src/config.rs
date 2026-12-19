use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct G515Config {
    #[serde(default = "default_g515_effect")]
    pub effect: String,
    #[serde(default = "default_g515_color")]
    pub color: String,
    #[serde(default = "default_g515_reactive_color")]
    pub reactive_color: String,
    #[serde(default = "default_g515_duration")]
    pub reactive_duration_ms: u64,
    #[serde(default = "default_g515_fade_in")]
    pub reactive_fade_in_ms: u64,
    #[serde(default = "default_g515_fade_out")]
    pub reactive_fade_out_ms: u64,
    #[serde(default = "default_100")]
    pub brightness: u8,
    #[serde(default = "default_100")]
    pub reactive_brightness: u8,
    #[serde(default = "default_5")]
    pub speed: u8,
    #[serde(default = "default_g515_dir")]
    pub direction: String,
}

fn default_g515_effect() -> String { "static".into() }
fn default_g515_color() -> String { "#00B8FC".into() }
fn default_g515_reactive_color() -> String { "#FF8800".into() }
fn default_g515_duration() -> u64 { 400 }
fn default_g515_fade_in() -> u64 { 200 }
fn default_g515_fade_out() -> u64 { 550 }
fn default_100() -> u8 { 100 }
fn default_5() -> u8 { 5 }
fn default_g515_dir() -> String { "Da Sinistra a Destra".into() }

impl Default for G515Config {
    fn default() -> Self {
        Self {
            effect: default_g515_effect(),
            color: default_g515_color(),
            reactive_color: default_g515_reactive_color(),
            reactive_duration_ms: default_g515_duration(),
            reactive_fade_in_ms: default_g515_fade_in(),
            reactive_fade_out_ms: default_g515_fade_out(),
            brightness: default_100(),
            reactive_brightness: default_100(),
            speed: default_5(),
            direction: default_g515_dir(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeathAdderConfig {
    #[serde(default = "default_dpi")]
    pub dpi: u32,
    #[serde(default = "default_poll_rate")]
    pub poll_rate: u32,
}

fn default_dpi() -> u32 { 1000 }
fn default_poll_rate() -> u32 { 1000 }

impl Default for DeathAdderConfig {
    fn default() -> Self {
        Self {
            dpi: default_dpi(),
            poll_rate: default_poll_rate(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralConfig {
    #[serde(default = "default_poll_interval")]
    pub poll_interval_sec: u64,
    #[serde(default = "default_true")]
    pub autostart: bool,
    #[serde(default = "default_false")]
    pub start_in_tray: bool,
    #[serde(default = "default_true")]
    pub show_battery_in_tray_text: bool,
    #[serde(default = "default_true")]
    pub low_battery_notify: bool,
    #[serde(default = "default_low_battery_threshold")]
    pub low_battery_threshold: u8,
}

fn default_poll_interval() -> u64 { 5 }
fn default_true() -> bool { true }
fn default_false() -> bool { false }
fn default_low_battery_threshold() -> u8 { 20 }

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            poll_interval_sec: default_poll_interval(),
            autostart: default_true(),
            start_in_tray: default_false(),
            show_battery_in_tray_text: default_true(),
            low_battery_notify: default_true(),
            low_battery_threshold: default_low_battery_threshold(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GearProfile {
    pub name: String,
    #[serde(default)]
    pub g515: G515Config,
    #[serde(default)]
    pub deathadder: DeathAdderConfig,
}

pub fn default_profiles() -> Vec<GearProfile> {
    vec![
        GearProfile {
            name: "Giorno (Reattivo)".into(),
            g515: G515Config {
                effect: "reactive".into(),
                color: "#00B8FC".into(),
                reactive_color: "#FF8800".into(),
                reactive_duration_ms: 400,
                reactive_fade_in_ms: 200,
                reactive_fade_out_ms: 550,
                brightness: 70,
                reactive_brightness: 100,
                speed: 5,
                direction: default_g515_dir(),
            },
            deathadder: DeathAdderConfig { dpi: 1000, poll_rate: 1000 },
        },
        GearProfile {
            name: "Gaming (Ripple)".into(),
            g515: G515Config {
                effect: "ripple".into(),
                color: "#1A0033".into(),
                reactive_color: "#FF0055".into(),
                reactive_duration_ms: 400,
                reactive_fade_in_ms: 120,
                reactive_fade_out_ms: 450,
                brightness: 60,
                reactive_brightness: 100,
                speed: 7,
                direction: default_g515_dir(),
            },
            deathadder: DeathAdderConfig { dpi: 800, poll_rate: 1000 },
        },
        GearProfile {
            name: "Lavoro (Statico)".into(),
            g515: G515Config {
                effect: "static".into(),
                color: "#FFFFFF".into(),
                reactive_color: "#00B8FC".into(),
                reactive_duration_ms: 400,
                reactive_fade_in_ms: 200,
                reactive_fade_out_ms: 550,
                brightness: 65,
                reactive_brightness: 100,
                speed: 5,
                direction: default_g515_dir(),
            },
            deathadder: DeathAdderConfig { dpi: 1200, poll_rate: 500 },
        },
        GearProfile {
            name: "Notte (LED Off)".into(),
            g515: G515Config {
                effect: "off".into(),
                color: "#000000".into(),
                reactive_color: "#FF8800".into(),
                reactive_duration_ms: 300,
                reactive_fade_in_ms: 150,
                reactive_fade_out_ms: 400,
                brightness: 0,
                reactive_brightness: 50,
                speed: 5,
                direction: default_g515_dir(),
            },
            deathadder: DeathAdderConfig { dpi: 800, poll_rate: 1000 },
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GearConfig {
    #[serde(default = "default_managed_devices")]
    pub managed_devices: Vec<String>,
    #[serde(default)]
    pub g515: G515Config,
    #[serde(default)]
    pub deathadder: DeathAdderConfig,
    #[serde(default)]
    pub general: GeneralConfig,
    #[serde(default = "default_profiles")]
    pub profiles: Vec<GearProfile>,
    #[serde(default)]
    pub active_profile: Option<String>,
}

fn default_managed_devices() -> Vec<String> {
    vec![
        "logitech_g515".into(),
        "razer_deathadder".into(),
        "razer_blackshark".into(),
    ]
}

impl Default for GearConfig {
    fn default() -> Self {
        Self {
            managed_devices: default_managed_devices(),
            g515: G515Config::default(),
            deathadder: DeathAdderConfig::default(),
            general: GeneralConfig::default(),
            profiles: default_profiles(),
            active_profile: None,
        }
    }
}

pub fn get_config_dir() -> PathBuf {
    if let Ok(p) = std::env::var("XDG_CONFIG_HOME") {
        PathBuf::from(p).join("gear-manager")
    } else if let Ok(h) = std::env::var("HOME") {
        PathBuf::from(h).join(".config").join("gear-manager")
    } else {
        PathBuf::from(".gear-manager")
    }
}

pub fn get_config_path() -> PathBuf {
    get_config_dir().join("config.json")
}

pub fn load_config() -> GearConfig {
    let path = get_config_path();
    if path.exists() {
        if let Ok(data) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<GearConfig>(&data) {
                if cfg.profiles.is_empty() {
                    cfg.profiles = default_profiles();
                }
                return cfg;
            }
        }
    }

    let default_cfg = GearConfig::default();
    let _ = save_config(&default_cfg);
    default_cfg
}

pub fn save_config(cfg: &GearConfig) -> bool {
    let dir = get_config_dir();
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let path = get_config_path();
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        return fs::write(path, json).is_ok();
    }
    false
}
