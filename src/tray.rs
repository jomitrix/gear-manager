use crate::devices::DeviceManager;
use crate::models::SystemSummary;
use ksni::menu::*;
use ksni::{Category, MenuItem, Status, ToolTip, Tray};
use std::process::Command;
use std::sync::{Arc, Mutex};

pub struct GearTray {
    pub summary: SystemSummary,
    pub mgr: Arc<Mutex<DeviceManager>>,
}

impl Tray for GearTray {
    fn id(&self) -> String {
        "gear-manager".into()
    }

    fn category(&self) -> Category {
        Category::Hardware
    }

    fn title(&self) -> String {
        "Gear Manager".into()
    }

    fn status(&self) -> Status {
        Status::Active
    }

    fn icon_name(&self) -> String {
        "gear-manager".into()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "⚡ Gear Manager — Stato Periferiche".into(),
            description: self.summary.tooltip.clone(),
            icon_name: "gear-manager".into(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = Command::new("gear-gui").spawn();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = Vec::new();

        items.push(
            StandardItem {
                label: "⚡ Gear Manager".into(),
                enabled: false,
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        for dev in &self.summary.devices {
            if dev.is_managed {
                let short_name = dev.name.replace("Logitech ", "").replace("Razer ", "");
                let bat_text = dev.battery.display_text();
                let label = format!("{} {}: {}", dev.icon, short_name, bat_text);
                items.push(
                    StandardItem {
                        label,
                        enabled: false,
                        ..Default::default()
                    }
                    .into(),
                );
            }
        }

        items.push(MenuItem::Separator);

        items.push(
            StandardItem {
                label: "🎛️ Apri Pannello di Controllo".into(),
                icon_name: "preferences-desktop-peripherals".into(),
                activate: Box::new(|_| {
                    let _ = Command::new("gear-gui").spawn();
                }),
                ..Default::default()
            }
            .into(),
        );

        let mgr_refresh = Arc::clone(&self.mgr);
        items.push(
            StandardItem {
                label: "🔄 Aggiorna Stato".into(),
                icon_name: "view-refresh".into(),
                activate: Box::new(move |this: &mut Self| {
                    if let Ok(mut m) = mgr_refresh.lock() {
                        m.refresh_all();
                        this.summary = m.get_summary();
                    }
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        items.push(
            StandardItem {
                label: "❌ Esci".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|_| {
                    let _ = std::fs::remove_file(crate::ipc::get_socket_path());
                    std::process::exit(0);
                }),
                ..Default::default()
            }
            .into(),
        );

        items
    }
}
