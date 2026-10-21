use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct G515Config {
    #[serde(default = "default_g515_effect")]
    pub effect: String,
    #[serde(default = "default_g515_color")]
    pub color: String,
    #[serde(default = "default_100")]
    pub brightness: u8,
    #[serde(default = "default_5")]
    pub speed: u8,
    #[serde(default = "default_g515_dir")]
    pub direction: String,
}

fn default_g515_effect() -> String { "static".into() }
fn default_g515_color() -> String { "#00B8FC".into() }
fn default_100() -> u8 { 100 }
fn default_5() -> u8 { 5 }
fn default_g515_dir() -> String { "Da Sinistra a Destra".into() }

impl Default for G515Config {
    fn default() -> Self {
        Self {
            effect: default_g515_effect(),
            color: default_g515_color(),
            brightness: default_100(),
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
}

fn default_poll_interval() -> u64 { 3 }
fn default_true() -> bool { true }
fn default_false() -> bool { false }

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            poll_interval_sec: default_poll_interval(),
            autostart: default_true(),
            start_in_tray: default_false(),
            show_battery_in_tray_text: default_true(),
        }
    }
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
            if let Ok(cfg) = serde_json::from_str::<GearConfig>(&data) {
                return cfg;
            }
        }
    }

    // Try migrating from legacy g515-manager config if present
    if let Ok(h) = std::env::var("HOME") {
        let old_path = PathBuf::from(h).join(".config").join("g515-manager").join("config.json");
        if old_path.exists() {
            if let Ok(data) = fs::read_to_string(&old_path) {
                if let Ok(cfg) = serde_json::from_str::<GearConfig>(&data) {
                    let _ = save_config(&cfg);
                    return cfg;
                }
            }
        }
    }

    let default_cfg = GearConfig::default();
    let _ = save_config(&default_cfg);
    default_cfg
}

pub fn save_config(cfg: &GearConfig) -> bool {
    let dir = get_config_dir();
    if let Err(_) = fs::create_dir_all(&dir) {
        return false;
    }
    let path = get_config_path();
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        return fs::write(path, json).is_ok();
    }
    false
}
