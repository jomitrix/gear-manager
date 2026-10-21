use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatteryInfo {
    pub percentage: Option<u8>,
    pub is_charging: bool,
    pub status: String,
    pub supported: bool,
}

impl BatteryInfo {
    pub fn unknown(status: &str) -> Self {
        Self {
            percentage: None,
            is_charging: false,
            status: status.to_string(),
            supported: true,
        }
    }

    pub fn display_text(&self) -> String {
        match self.percentage {
            Some(p) => {
                let chg = if self.is_charging { " ⚡" } else { "" };
                format!("{}%{chg} ({})", p, self.status)
            }
            None => self.status.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceStatus {
    pub id: String,
    pub name: String,
    pub device_type: String,
    pub icon: String,
    pub is_connected: bool,
    pub is_online: bool,
    pub is_managed: bool,
    pub connection_info: String,
    pub battery: BatteryInfo,
    pub extra_info: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSummary {
    pub devices: Vec<DeviceStatus>,
    pub tray_text: String,
    pub tooltip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcRequest {
    Status,
    Battery { json: bool },
    List,
    Manage { device_id: String, state: bool },
    KeyboardEffect {
        effect: String,
        color: Option<String>,
        brightness: Option<u8>,
        speed: Option<u8>,
        direction: Option<String>,
    },
    KeyboardColor {
        color: String,
        brightness: Option<u8>,
    },
    KeyboardBrightness {
        level: u8,
    },
    KeyboardOff,
    MouseDpi {
        dpi: u32,
    },
    MousePollRate {
        rate: u32,
    },
    ReloadConfig,
    OpenGui,
    Refresh,
    Quit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcResponse {
    pub success: bool,
    pub message: String,
    pub summary: Option<SystemSummary>,
}
