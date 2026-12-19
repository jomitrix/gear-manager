use crate::devices::DeviceManager;
use crate::models::SystemSummary;
use ksni::menu::*;
use ksni::{Category, MenuItem, Status, ToolTip, Tray};
use std::process::Command;
use std::sync::{Arc, Mutex};

pub struct GearTray {
    pub summary: SystemSummary,
    pub profiles: Vec<String>,
    pub active_profile: Option<String>,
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

        if !self.profiles.is_empty() {
            items.push(MenuItem::Separator);

            let mut prof_items: Vec<MenuItem<Self>> = Vec::new();
            for pname in &self.profiles {
                let is_active = self.active_profile.as_deref() == Some(pname.as_str());
                let label = if is_active {
                    format!("✓ {pname}")
                } else {
                    format!("   {pname}")
                };
                let mgr_prof = Arc::clone(&self.mgr);
                let target_name = pname.clone();
                prof_items.push(
                    StandardItem {
                        label,
                        activate: Box::new(move |this: &mut Self| {
                            if let Ok(mut m) = mgr_prof.lock() {
                                if m.apply_profile(&target_name).is_ok() {
                                    this.summary = m.get_summary();
                                    this.profiles = m
                                        .config
                                        .profiles
                                        .iter()
                                        .map(|p| p.name.clone())
                                        .collect();
                                    this.active_profile = m.config.active_profile.clone();
                                }
                            }
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }

            items.push(
                SubMenu {
                    label: "🎨 Profili Rapidi".into(),
                    icon_name: "preferences-desktop-theme".into(),
                    submenu: prof_items,
                    ..Default::default()
                }
                .into(),
            );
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
                        m.check_low_battery_notifications();
                        this.summary = m.get_summary();
                        this.profiles = m
                            .config
                            .profiles
                            .iter()
                            .map(|p| p.name.clone())
                            .collect();
                        this.active_profile = m.config.active_profile.clone();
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
