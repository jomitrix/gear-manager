mod config;
mod ipc_client;
mod models;

use crate::config::{load_config, GearConfig};
use crate::ipc_client::{
    ensure_daemon_running, has_systemd_user_unit, is_autostart_enabled, is_daemon_running,
    send_request, set_autostart_enabled,
};
use crate::models::{IpcRequest, IpcResponse, SystemSummary};

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Adjustment, AlertDialog, Align, Application, ApplicationWindow, Box as GtkBox, Button,
    CheckButton, ColorDialog, ColorDialogButton, DrawingArea, DropDown, Entry, Frame, Grid, Label,
    Notebook, Orientation, PolicyType, ProgressBar, Scale, ScrolledWindow, SpinButton, StringList,
    Window,
};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

const APP_ID: &str = "io.github.jomi.gear-manager";

const KEYBOARD_EFFECTS: &[(&str, &str)] = &[
    ("static", "Statico (Colore fisso)"),
    ("reactive", "Reattivo (Al tocco del tasto)"),
    ("reactive_rainbow", "Reattivo Arcobaleno (Colore per tasto)"),
    ("ripple", "Ripple (Onda al tocco)"),
    ("heatmap", "Heatmap (Mappa termica digitazione)"),
    ("breathe", "Respiro (Breathing)"),
    ("cycle", "Ciclo Colori (Rainbow)"),
    ("wave", "Onda (Color Wave)"),
    ("off", "Spento (LED Off)"),
];

const WAVE_DIRECTIONS: &[&str] = &[
    "Da Sinistra a Destra",
    "Da Destra a Sinistra",
    "Dal Centro all'Esterno",
    "Dall'Esterno al Centro",
    "Dall'Alto al Basso",
    "Dal Basso all'Alto",
];

const BASE_COLOR_PRESETS: &[(&str, &str)] = &[
    ("#00B8FC", "Cyan Logitech"),
    ("#00FF88", "Verde Smeraldo"),
    ("#FF0055", "Magenta Neon"),
    ("#FF8800", "Arancione Ambra"),
    ("#AA00FF", "Viola Profondo"),
    ("#FFFFFF", "Bianco Puro"),
    ("#000000", "Spento / Sfondo Scuro"),
];

const REACTIVE_COLOR_PRESETS: &[(&str, &str)] = &[
    ("#FF8800", "Arancione Ambra"),
    ("#FFFFFF", "Bianco Puro"),
    ("#00FF88", "Verde Smeraldo"),
    ("#00B8FC", "Cyan Logitech"),
    ("#FF0055", "Magenta Neon"),
    ("#FFD700", "Giallo Oro"),
];

// (label, fade_in_ms, hold_ms, fade_out_ms, tooltip)
const FADE_PRESETS: &[(&str, u64, u64, u64, &str)] = &[
    (
        "⚡ Scattante",
        60,
        150,
        220,
        "Risposta rapida: 60ms entrata · 150ms permanenza · 220ms uscita",
    ),
    (
        "✨ Bilanciata",
        200,
        400,
        550,
        "Dissolvenza fluida: 200ms entrata · 400ms permanenza · 550ms uscita",
    ),
    (
        "🌊 Morbida",
        380,
        650,
        1100,
        "Scia lenta e morbida: 380ms entrata · 650ms permanenza · 1100ms uscita",
    ),
];

const MOUSE_DPI_PRESETS: &[u32] = &[600, 800, 1000, 1200, 1600];
const MOUSE_POLL_RATES: &[(&str, u32)] = &[("125 Hz", 125), ("500 Hz", 500), ("1000 Hz", 1000)];

fn is_per_key_effect(eff: &str) -> bool {
    matches!(eff, "reactive" | "reactive_rainbow" | "ripple" | "heatmap")
}

fn canonical_effect_key(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "static" | "statico" | "color" | "solid" => "static",
        "reactive" | "reattivo" | "echopress" | "echo" => "reactive",
        "reactive_rainbow" | "rainbow_reactive" | "arcobaleno_reattivo" | "random" => {
            "reactive_rainbow"
        }
        "ripple" | "onda_tocco" => "ripple",
        "heatmap" | "mappa_termica" => "heatmap",
        "breathe" | "respiro" | "pulse" => "breathe",
        "cycle" | "ciclo" | "rainbow" | "spettro" | "ciclo colori" => "cycle",
        "wave" | "onda" | "colorwave" => "wave",
        "off" | "spento" | "disabled" => "off",
        _ => "static",
    }
}

fn effect_index_for_key(key: &str) -> u32 {
    KEYBOARD_EFFECTS
        .iter()
        .position(|(k, _)| *k == key)
        .unwrap_or(0) as u32
}

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let s = hex.trim().trim_start_matches('#');
    let expanded = if s.len() == 3 {
        let mut out = String::with_capacity(6);
        for c in s.chars() {
            out.push(c);
            out.push(c);
        }
        out
    } else if s.len() == 6 {
        s.to_string()
    } else {
        return None;
    };
    let r = u8::from_str_radix(&expanded[0..2], 16).ok()?;
    let g = u8::from_str_radix(&expanded[2..4], 16).ok()?;
    let b = u8::from_str_radix(&expanded[4..6], 16).ok()?;
    Some((r, g, b))
}

fn normalize_hex(input: &str, fallback: &str) -> String {
    if let Some((r, g, b)) = parse_hex_rgb(input) {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        fallback.to_string()
    }
}

fn hex_to_rgba(hex: &str, fallback: &str) -> gdk::RGBA {
    let (r, g, b) = parse_hex_rgb(hex)
        .or_else(|| parse_hex_rgb(fallback))
        .unwrap_or((0, 184, 252));
    gdk::RGBA::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
}

fn rgba_to_hex(rgba: &gdk::RGBA) -> String {
    let r = (rgba.red().clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgba.green().clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgba.blue().clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Theme-proof color swatch button using a DrawingArea (renders cleanly over any GTK4 theme).
fn make_swatch_button(hex: &str, tooltip: &str) -> Button {
    let (r, g, b) = parse_hex_rgb(hex).unwrap_or((0, 184, 252));
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;

    let area = DrawingArea::new();
    area.set_content_width(18);
    area.set_content_height(18);
    area.set_draw_func(move |_, cr, w, h| {
        let wf = w as f64;
        let hf = h as f64;
        cr.set_source_rgb(rf, gf, bf);
        cr.rectangle(1.0, 1.0, (wf - 2.0).max(1.0), (hf - 2.0).max(1.0));
        let _ = cr.fill();
        cr.set_source_rgba(0.55, 0.55, 0.55, 0.85);
        cr.set_line_width(1.0);
        cr.rectangle(0.5, 0.5, (wf - 1.0).max(1.0), (hf - 1.0).max(1.0));
        let _ = cr.stroke();
    });

    let btn = Button::new();
    btn.set_child(Some(&area));
    btn.set_tooltip_text(Some(tooltip));
    btn.set_has_frame(true);
    btn.set_size_request(28, 28);
    btn
}

fn form_row_label(text: &str) -> Label {
    let lbl = Label::new(Some(text));
    lbl.set_halign(Align::Start);
    lbl.set_width_chars(22);
    lbl.set_xalign(0.0);
    lbl
}

fn make_form_row(label: &Label, content: &impl IsA<gtk4::Widget>) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 10);
    row.set_valign(Align::Center);
    row.append(label);
    content.set_hexpand(true);
    row.append(content);
    row
}

struct GuiState {
    config: GearConfig,
    last_synced_profile: Option<String>,
    last_active_bri: u8,
    daemon_connected: bool,
    poll_source: Option<glib::SourceId>,
    status_clear_source: Option<glib::SourceId>,
}

struct GuiApp {
    window: ApplicationWindow,
    syncing: Cell<bool>,
    state: RefCell<GuiState>,

    // Overview
    chk_kb: CheckButton,
    pbar_kb: ProgressBar,
    lbl_kb_status: Label,
    chk_mouse: CheckButton,
    pbar_mouse: ProgressBar,
    lbl_mouse_status: Label,
    chk_hs: CheckButton,
    pbar_hs: ProgressBar,
    lbl_hs_status: Label,

    // Profiles
    dd_profiles: DropDown,
    btn_prof_apply: Button,
    btn_prof_delete: Button,

    // Keyboard tab widgets & rows
    dd_kb_effect: DropDown,
    row_kb_color: GtkBox,
    btn_kb_color: ColorDialogButton,
    entry_kb_hex: Entry,
    row_kb_presets: GtkBox,

    row_kb_react_color: GtkBox,
    lbl_kb_react_color: Label,
    btn_kb_react_color: ColorDialogButton,
    entry_kb_react_hex: Entry,
    row_kb_react_presets: GtkBox,

    row_kb_bri: GtkBox,
    lbl_kb_bri: Label,
    scale_kb_bri: Scale,
    lbl_kb_bri_val: Label,

    row_kb_react_bri: GtkBox,
    scale_kb_react_bri: Scale,
    lbl_kb_react_bri_val: Label,

    row_kb_fade_presets: GtkBox,
    row_kb_fade_in: GtkBox,
    scale_kb_fade_in: Scale,
    spin_kb_fade_in: SpinButton,

    row_kb_duration: GtkBox,
    scale_kb_duration: Scale,
    spin_kb_duration: SpinButton,

    row_kb_fade_out: GtkBox,
    scale_kb_fade_out: Scale,
    spin_kb_fade_out: SpinButton,

    row_kb_speed: GtkBox,
    lbl_kb_speed: Label,
    spin_kb_speed: SpinButton,

    row_kb_dir: GtkBox,
    dd_kb_dir: DropDown,

    // Mouse tab
    scale_dpi: Scale,
    spin_dpi: SpinButton,
    dd_poll: DropDown,
    lbl_mouse_backend: Label,

    // Headset tab
    lbl_hs_bat_detail: Label,
    lbl_hs_audio: Label,

    // Settings tab
    spin_interval: SpinButton,
    chk_low_bat: CheckButton,
    spin_low_bat_threshold: SpinButton,
    lbl_daemon_status: Label,
    chk_autostart: CheckButton,

    // Status bar
    lbl_status: Label,
}

impl GuiApp {
    fn show_status(self: &Rc<Self>, text: &str, timeout_ms: u64) {
        self.lbl_status.set_text(text);
        if let Some(old) = self.state.borrow_mut().status_clear_source.take() {
            old.remove();
        }
        if timeout_ms > 0 {
            let app_weak = Rc::downgrade(self);
            let id = glib::timeout_add_local_once(Duration::from_millis(timeout_ms), move || {
                if let Some(app) = app_weak.upgrade() {
                    app.state.borrow_mut().status_clear_source = None;
                    app.lbl_status.set_text("Pronto.");
                }
            });
            self.state.borrow_mut().status_clear_source = Some(id);
        }
    }

    fn ipc_call(self: &Rc<Self>, req: &IpcRequest) -> Option<IpcResponse> {
        if !is_daemon_running() {
            ensure_daemon_running(2000);
        }
        let resp = send_request(req).ok();
        let connected = resp.is_some();
        self.state.borrow_mut().daemon_connected = connected;
        self.update_daemon_badge();
        resp
    }

    fn update_daemon_badge(&self) {
        let connected = self.state.borrow().daemon_connected;
        if connected {
            let mode = if has_systemd_user_unit() {
                "systemd --user"
            } else {
                "background"
            };
            self.lbl_daemon_status
                .set_text(&format!("🟢 Connesso a gear-daemon ({mode})"));
        } else {
            self.lbl_daemon_status
                .set_text("🔴 gear-daemon non raggiungibile");
        }
    }

    fn current_kb_effect_key(&self) -> &'static str {
        let idx = self.dd_kb_effect.selected() as usize;
        KEYBOARD_EFFECTS.get(idx).map(|(k, _)| *k).unwrap_or("static")
    }

    fn selected_profile_name(&self) -> Option<String> {
        let item = self.dd_profiles.selected_item()?;
        let str_obj = item.downcast_ref::<gtk4::StringObject>()?;
        let s = str_obj.string().to_string();
        if s.trim().is_empty() {
            None
        } else {
            Some(s)
        }
    }

    fn sync_profiles_dropdown(&self) {
        let (names, active) = {
            let st = self.state.borrow();
            let names: Vec<String> = st.config.profiles.iter().map(|p| p.name.clone()).collect();
            (names, st.config.active_profile.clone())
        };
        let prev_selected = self.selected_profile_name();

        let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let model = StringList::new(&refs);

        let was_syncing = self.syncing.get();
        self.syncing.set(true);
        self.dd_profiles.set_model(Some(&model));

        if !names.is_empty() {
            let target = active.as_deref().or(prev_selected.as_deref());
            if let Some(t) = target {
                if let Some(pos) = names.iter().position(|n| n == t) {
                    self.dd_profiles.set_selected(pos as u32);
                } else {
                    self.dd_profiles.set_selected(0);
                }
            } else {
                self.dd_profiles.set_selected(0);
            }
        }
        self.btn_prof_apply.set_sensitive(!names.is_empty());
        self.btn_prof_delete.set_sensitive(!names.is_empty());
        self.syncing.set(was_syncing);
    }

    fn update_kb_rows_visibility(&self, eff: &str) {
        let has_base_color = matches!(
            eff,
            "static" | "reactive" | "reactive_rainbow" | "ripple" | "heatmap" | "breathe"
        );
        let has_react_color = matches!(eff, "reactive" | "ripple");
        let has_base_bri = eff != "off";
        let has_react_bri = is_per_key_effect(eff);
        let has_fade = matches!(eff, "reactive" | "reactive_rainbow");
        let has_speed = matches!(eff, "ripple" | "heatmap" | "breathe" | "cycle" | "wave");
        let has_dir = eff == "wave";

        self.row_kb_color.set_visible(has_base_color);
        self.row_kb_presets.set_visible(has_base_color);
        self.row_kb_react_color.set_visible(has_react_color);
        self.row_kb_react_presets.set_visible(has_react_color);
        self.row_kb_bri.set_visible(has_base_bri);
        self.row_kb_react_bri.set_visible(has_react_bri);
        self.row_kb_fade_presets.set_visible(has_fade);
        self.row_kb_fade_in.set_visible(has_fade);
        self.row_kb_duration.set_visible(has_fade);
        self.row_kb_fade_out.set_visible(has_fade);
        self.row_kb_speed.set_visible(has_speed);
        self.row_kb_dir.set_visible(has_dir);

        self.lbl_kb_bri.set_text(if is_per_key_effect(eff) {
            "Luminosità Base:"
        } else {
            "Luminosità:"
        });
        self.lbl_kb_react_color.set_text(if eff == "ripple" {
            "Colore Onda Ripple:"
        } else {
            "Colore al Tocco:"
        });
        self.lbl_kb_speed.set_text(match eff {
            "heatmap" => "Raffreddamento (1-10):",
            "ripple" => "Velocità Ripple (1-10):",
            _ => "Velocità Effetto (1-10):",
        });
    }

    fn load_ui_from_config(&self) {
        let cfg = self.state.borrow().config.clone();
        if cfg.g515.brightness > 0 {
            self.state.borrow_mut().last_active_bri = cfg.g515.brightness;
        }

        self.syncing.set(true);

        // 1. Managed devices checkboxes
        self.chk_kb
            .set_active(cfg.managed_devices.iter().any(|d| d == "logitech_g515"));
        self.chk_mouse
            .set_active(cfg.managed_devices.iter().any(|d| d == "razer_deathadder"));
        self.chk_hs
            .set_active(cfg.managed_devices.iter().any(|d| d == "razer_blackshark"));

        // 2. Profiles dropdown
        self.sync_profiles_dropdown();

        // 3. Keyboard controls
        let eff_key = canonical_effect_key(&cfg.g515.effect);
        self.dd_kb_effect.set_selected(effect_index_for_key(eff_key));

        let base_hex = normalize_hex(&cfg.g515.color, "#00B8FC");
        self.entry_kb_hex.set_text(&base_hex);
        self.btn_kb_color.set_rgba(&hex_to_rgba(&base_hex, "#00B8FC"));

        let react_hex = normalize_hex(&cfg.g515.reactive_color, "#FF8800");
        self.entry_kb_react_hex.set_text(&react_hex);
        self.btn_kb_react_color
            .set_rgba(&hex_to_rgba(&react_hex, "#FF8800"));

        let bri = cfg.g515.brightness.min(100);
        self.scale_kb_bri.set_value(bri as f64);
        self.lbl_kb_bri_val.set_text(&format!("{bri}%"));

        let rbri = cfg.g515.reactive_brightness.clamp(1, 100);
        self.scale_kb_react_bri.set_value(rbri as f64);
        self.lbl_kb_react_bri_val.set_text(&format!("{rbri}%"));

        let fi = cfg.g515.reactive_fade_in_ms.min(1500) as f64;
        self.scale_kb_fade_in.set_value(fi);
        self.spin_kb_fade_in.set_value(fi);

        let dur = cfg.g515.reactive_duration_ms.min(5000) as f64;
        self.scale_kb_duration.set_value(dur);
        self.spin_kb_duration.set_value(dur);

        let fo = cfg.g515.reactive_fade_out_ms.min(3000) as f64;
        self.scale_kb_fade_out.set_value(fo);
        self.spin_kb_fade_out.set_value(fo);

        self.spin_kb_speed
            .set_value(cfg.g515.speed.clamp(1, 10) as f64);

        let dir_pos = WAVE_DIRECTIONS
            .iter()
            .position(|d| d.eq_ignore_ascii_case(&cfg.g515.direction))
            .unwrap_or(0) as u32;
        self.dd_kb_dir.set_selected(dir_pos);

        self.update_kb_rows_visibility(eff_key);

        // 4. Mouse controls
        let dpi = cfg.deathadder.dpi.clamp(100, 26000);
        self.scale_dpi.set_value(dpi.min(16000) as f64);
        self.spin_dpi.set_value(dpi as f64);

        let poll_pos = MOUSE_POLL_RATES
            .iter()
            .position(|(_, r)| *r == cfg.deathadder.poll_rate)
            .unwrap_or(2) as u32;
        self.dd_poll.set_selected(poll_pos);

        // 5. General settings
        let interval = cfg.general.poll_interval_sec.clamp(2, 60);
        self.spin_interval.set_value(interval as f64);

        let low_notify = cfg.general.low_battery_notify;
        let low_thresh = cfg.general.low_battery_threshold.clamp(5, 50);
        self.chk_low_bat.set_active(low_notify);
        self.spin_low_bat_threshold.set_value(low_thresh as f64);
        self.spin_low_bat_threshold.set_sensitive(low_notify);

        self.chk_autostart.set_active(is_autostart_enabled());

        self.syncing.set(false);
    }

    fn update_overview(&self, summary: &SystemSummary) {
        for dev in &summary.devices {
            let bat = &dev.battery;
            let chg = if bat.is_charging { " ⚡" } else { "" };
            let (frac, pbar_txt, status_txt) = match bat.percentage {
                Some(p) => (
                    (p as f64 / 100.0).clamp(0.0, 1.0),
                    format!("{p}%{chg}"),
                    format!("{} ({})", dev.connection_info, bat.status),
                ),
                None => (0.0, "--".to_string(), bat.status.clone()),
            };

            match dev.id.as_str() {
                "logitech_g515" => {
                    self.pbar_kb.set_fraction(frac);
                    self.pbar_kb.set_text(Some(&pbar_txt));
                    self.lbl_kb_status.set_text(&status_txt);
                }
                "razer_deathadder" => {
                    self.pbar_mouse.set_fraction(frac);
                    self.pbar_mouse.set_text(Some(&pbar_txt));
                    self.lbl_mouse_status.set_text(&status_txt);
                    if let Some(ref extra) = dev.extra_info {
                        self.lbl_mouse_backend
                            .set_text(&format!("OpenRazer — {extra}"));
                    }
                }
                "razer_blackshark" => {
                    self.pbar_hs.set_fraction(frac);
                    self.pbar_hs.set_text(Some(&pbar_txt));
                    self.lbl_hs_status.set_text(&status_txt);
                    let detail = match bat.percentage {
                        Some(p) => format!("{p}%{chg} ({})", bat.status),
                        None => bat.status.clone(),
                    };
                    self.lbl_hs_bat_detail.set_text(&detail);
                    if let Some(ref extra) = dev.extra_info {
                        self.lbl_hs_audio.set_text(&format!("PipeWire: {extra}"));
                    } else if dev.is_connected {
                        self.lbl_hs_audio.set_text("Dispositivo audio rilevato");
                    } else {
                        self.lbl_hs_audio.set_text("Non connesso");
                    }
                }
                _ => {}
            }
        }
    }

    fn refresh_all_devices(self: &Rc<Self>, force_hw: bool) {
        let req = if force_hw {
            IpcRequest::Refresh
        } else {
            IpcRequest::GetConfig
        };
        if let Some(resp) = self.ipc_call(&req) {
            if resp.success {
                if let Some(ref summary) = resp.summary {
                    self.update_overview(summary);
                }
                if let Some(new_cfg) = resp.config {
                    let external_profile_changed = {
                        let mut st = self.state.borrow_mut();
                        let changed = new_cfg.active_profile != st.last_synced_profile;
                        if changed {
                            st.last_synced_profile = new_cfg.active_profile.clone();
                            st.config = new_cfg;
                        } else {
                            st.config.profiles = new_cfg.profiles;
                            st.config.managed_devices = new_cfg.managed_devices;
                        }
                        changed
                    };
                    if external_profile_changed {
                        self.load_ui_from_config();
                    }
                }
                if force_hw {
                    self.show_status("Stato periferiche aggiornato ✓", 3000);
                }
            }
        } else {
            self.show_status(
                "⚠️ gear-daemon non risponde. Usa 'Avvia / Riconnetti' in Impostazioni.",
                4000,
            );
        }
    }

    fn restart_poll_timer(self: &Rc<Self>, interval_sec: u64) {
        if let Some(old) = self.state.borrow_mut().poll_source.take() {
            old.remove();
        }
        let secs = interval_sec.clamp(2, 60) as u32;
        let app_weak = Rc::downgrade(self);
        let id = glib::timeout_add_seconds_local(secs, move || {
            if let Some(app) = app_weak.upgrade() {
                app.refresh_all_devices(false);
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
        self.state.borrow_mut().poll_source = Some(id);
    }

    fn set_kb_color_ui(&self, hex: &str) {
        let norm = normalize_hex(hex, "#00B8FC");
        let was_off = self.current_kb_effect_key() == "off";

        self.syncing.set(true);
        self.entry_kb_hex.set_text(&norm);
        self.btn_kb_color.set_rgba(&hex_to_rgba(&norm, "#00B8FC"));
        if was_off {
            self.dd_kb_effect.set_selected(effect_index_for_key("static"));
            if self.scale_kb_bri.value() < 1.0 {
                let restored = self.state.borrow().last_active_bri.max(1);
                self.scale_kb_bri.set_value(restored as f64);
                self.lbl_kb_bri_val.set_text(&format!("{restored}%"));
            }
            self.update_kb_rows_visibility("static");
        }
        self.syncing.set(false);
    }

    fn set_kb_react_color_ui(&self, hex: &str) {
        let norm = normalize_hex(hex, "#FF8800");
        self.syncing.set(true);
        self.entry_kb_react_hex.set_text(&norm);
        self.btn_kb_react_color
            .set_rgba(&hex_to_rgba(&norm, "#FF8800"));
        self.syncing.set(false);
    }

    fn send_kb_ipc_from_ui(self: &Rc<Self>) -> Option<IpcResponse> {
        let eff = self.current_kb_effect_key();
        if eff == "off" {
            return self.ipc_call(&IpcRequest::KeyboardOff);
        }

        let color = normalize_hex(&self.entry_kb_hex.text(), "#00B8FC");
        let react_color = normalize_hex(&self.entry_kb_react_hex.text(), "#FF8800");
        self.syncing.set(true);
        self.entry_kb_hex.set_text(&color);
        self.btn_kb_color.set_rgba(&hex_to_rgba(&color, "#00B8FC"));
        self.entry_kb_react_hex.set_text(&react_color);
        self.btn_kb_react_color
            .set_rgba(&hex_to_rgba(&react_color, "#FF8800"));
        self.syncing.set(false);

        let mut bri = self.scale_kb_bri.value().round().clamp(0.0, 100.0) as u8;
        if bri == 0 && !is_per_key_effect(eff) {
            bri = self.state.borrow().last_active_bri.max(1);
            self.syncing.set(true);
            self.scale_kb_bri.set_value(bri as f64);
            self.lbl_kb_bri_val.set_text(&format!("{bri}%"));
            self.syncing.set(false);
        }

        let react_bri = self
            .scale_kb_react_bri
            .value()
            .round()
            .clamp(1.0, 100.0) as u8;
        let fade_in_ms = self.spin_kb_fade_in.value().round().max(0.0) as u64;
        let duration_ms = self.spin_kb_duration.value().round().max(0.0) as u64;
        let fade_out_ms = self.spin_kb_fade_out.value().round().max(0.0) as u64;
        let speed = self.spin_kb_speed.value().round().clamp(1.0, 10.0) as u8;
        let dir_idx = self.dd_kb_dir.selected() as usize;
        let direction = WAVE_DIRECTIONS
            .get(dir_idx)
            .copied()
            .unwrap_or(WAVE_DIRECTIONS[0])
            .to_string();

        self.ipc_call(&IpcRequest::KeyboardEffect {
            effect: eff.to_string(),
            color: Some(color),
            reactive_color: Some(react_color),
            reactive_duration_ms: Some(duration_ms),
            reactive_fade_in_ms: Some(fade_in_ms),
            reactive_fade_out_ms: Some(fade_out_ms),
            brightness: Some(bri),
            reactive_brightness: Some(react_bri),
            speed: Some(speed),
            direction: Some(direction),
        })
    }

    fn apply_kb_lighting(self: &Rc<Self>, ensure_autostart: bool) {
        let resp = self.send_kb_ipc_from_ui();
        if ensure_autostart {
            let want_auto = self.state.borrow().config.general.autostart;
            if want_auto && !is_autostart_enabled() {
                set_autostart_enabled(true);
                self.syncing.set(true);
                self.chk_autostart.set_active(true);
                self.syncing.set(false);
            }
        }
        if let Some(r) = resp {
            if let Some(cfg) = r.config {
                let mut st = self.state.borrow_mut();
                st.last_synced_profile = cfg.active_profile.clone();
                st.config = cfg;
            }
            if let Some(ref summary) = r.summary {
                self.update_overview(summary);
            }
            if r.success {
                if ensure_autostart {
                    self.show_status(
                        &format!("💾 Predefinito salvato e attivato ({}) ✓", r.message),
                        5000,
                    );
                } else {
                    self.show_status(&format!("✨ {} ✓", r.message), 5000);
                }
            } else {
                self.show_status(&format!("⚠️ {}", r.message), 5000);
            }
        } else {
            self.show_status("⚠️ gear-daemon non raggiungibile.", 5000);
        }
    }

    fn turn_off_kb_lighting(self: &Rc<Self>) {
        let cur_bri = self.scale_kb_bri.value().round() as u8;
        if cur_bri > 0 {
            self.state.borrow_mut().last_active_bri = cur_bri;
        }
        let resp = self.ipc_call(&IpcRequest::KeyboardOff);

        self.syncing.set(true);
        self.scale_kb_bri.set_value(0.0);
        self.lbl_kb_bri_val.set_text("0%");
        self.dd_kb_effect.set_selected(effect_index_for_key("off"));
        self.update_kb_rows_visibility("off");
        self.syncing.set(false);

        if let Some(r) = resp {
            if let Some(cfg) = r.config {
                let mut st = self.state.borrow_mut();
                st.last_synced_profile = cfg.active_profile.clone();
                st.config = cfg;
            }
            if let Some(ref summary) = r.summary {
                self.update_overview(summary);
            }
        }
        self.show_status("🌑 LED tastiera spenti ✓", 4000);
    }

    fn apply_mouse_settings(self: &Rc<Self>) {
        let dpi = self.spin_dpi.value().round().clamp(100.0, 26000.0) as u32;
        let poll_idx = self.dd_poll.selected() as usize;
        let poll_rate = MOUSE_POLL_RATES
            .get(poll_idx)
            .map(|(_, r)| *r)
            .unwrap_or(1000);

        let r1 = self.ipc_call(&IpcRequest::MouseDpi { dpi });
        let r2 = self.ipc_call(&IpcRequest::MousePollRate { rate: poll_rate });

        let ok = r1.as_ref().map(|r| r.success).unwrap_or(false)
            || r2.as_ref().map(|r| r.success).unwrap_or(false);

        if let Some(r) = r2.or(r1) {
            if let Some(cfg) = r.config {
                let mut st = self.state.borrow_mut();
                st.last_synced_profile = cfg.active_profile.clone();
                st.config = cfg;
            }
            if let Some(ref summary) = r.summary {
                self.update_overview(summary);
            }
        }

        if ok {
            self.show_status(
                &format!("🖱️ Mouse: DPI={dpi}, Polling={poll_rate} Hz applicati ✓"),
                4000,
            );
        } else {
            self.show_status("⚠️ Impossibile applicare le impostazioni al mouse.", 4000);
        }
    }

    fn open_save_profile_dialog(self: &Rc<Self>) {
        let suggested = self
            .state
            .borrow()
            .config
            .active_profile
            .clone()
            .or_else(|| self.selected_profile_name())
            .unwrap_or_default();

        let dialog = Window::builder()
            .title("Salva Profilo")
            .transient_for(&self.window)
            .modal(true)
            .resizable(false)
            .default_width(380)
            .build();

        let vbox = GtkBox::new(Orientation::Vertical, 10);
        vbox.set_margin_top(14);
        vbox.set_margin_bottom(14);
        vbox.set_margin_start(14);
        vbox.set_margin_end(14);

        let lbl = Label::new(Some(
            "Nome del profilo (salva le impostazioni correnti di tastiera e mouse):",
        ));
        lbl.set_wrap(true);
        lbl.set_halign(Align::Start);
        vbox.append(&lbl);

        let entry = Entry::new();
        entry.set_text(&suggested);
        entry.set_activates_default(true);
        vbox.append(&entry);

        let btns = GtkBox::new(Orientation::Horizontal, 8);
        btns.set_halign(Align::End);
        let btn_cancel = Button::with_label("Annulla");
        btn_cancel.set_height_request(30);
        let btn_save = Button::with_label("Salva Profilo");
        btn_save.set_height_request(30);
        btn_save.add_css_class("suggested-action");
        btns.append(&btn_cancel);
        btns.append(&btn_save);
        vbox.append(&btns);

        dialog.set_child(Some(&vbox));
        dialog.set_default_widget(Some(&btn_save));

        let dlg_c = dialog.clone();
        btn_cancel.connect_clicked(move |_| dlg_c.close());

        let app_c = Rc::clone(self);
        let dlg_s = dialog.clone();
        let entry_c = entry.clone();
        let do_save = move || {
            let name = entry_c.text().trim().to_string();
            if name.is_empty() {
                return;
            }
            // Push current UI keyboard & mouse values before snapshotting profile
            let _ = app_c.send_kb_ipc_from_ui();
            let dpi = app_c.spin_dpi.value().round().clamp(100.0, 26000.0) as u32;
            let poll_idx = app_c.dd_poll.selected() as usize;
            let poll_rate = MOUSE_POLL_RATES
                .get(poll_idx)
                .map(|(_, r)| *r)
                .unwrap_or(1000);
            let _ = app_c.ipc_call(&IpcRequest::MouseDpi { dpi });
            let _ = app_c.ipc_call(&IpcRequest::MousePollRate { rate: poll_rate });

            if let Some(resp) = app_c.ipc_call(&IpcRequest::SaveProfile { name: name.clone() }) {
                if resp.success {
                    if let Some(cfg) = resp.config {
                        let mut st = app_c.state.borrow_mut();
                        st.last_synced_profile = cfg.active_profile.clone();
                        st.config = cfg;
                    }
                    app_c.sync_profiles_dropdown();
                    app_c.show_status(&format!("💾 Profilo '{name}' salvato ✓"), 5000);
                } else {
                    app_c.show_status(&format!("⚠️ {}", resp.message), 5000);
                }
            } else {
                app_c.show_status("⚠️ gear-daemon non raggiungibile.", 5000);
            }
            dlg_s.close();
        };

        let do_save_rc = Rc::new(do_save);
        let f1 = Rc::clone(&do_save_rc);
        btn_save.connect_clicked(move |_| f1());
        let f2 = Rc::clone(&do_save_rc);
        entry.connect_activate(move |_| f2());

        dialog.present();
    }

    fn open_delete_profile_dialog(self: &Rc<Self>) {
        let Some(name) = self.selected_profile_name() else {
            return;
        };
        let alert = AlertDialog::builder()
            .message("Elimina Profilo")
            .detail(format!("Eliminare definitivamente il profilo '{name}'?"))
            .buttons(["Annulla", "Elimina"])
            .cancel_button(0)
            .default_button(1)
            .modal(true)
            .build();

        let app_c = Rc::clone(self);
        alert.choose(Some(&self.window), None::<&gtk4::gio::Cancellable>, move |res| {
            if matches!(res, Ok(1)) {
                if let Some(resp) = app_c.ipc_call(&IpcRequest::DeleteProfile { name: name.clone() }) {
                    if resp.success {
                        if let Some(cfg) = resp.config {
                            let mut st = app_c.state.borrow_mut();
                            st.last_synced_profile = cfg.active_profile.clone();
                            st.config = cfg;
                        }
                        app_c.sync_profiles_dropdown();
                        app_c.show_status(&format!("🗑️ Profilo '{name}' eliminato."), 4000);
                    } else {
                        app_c.show_status(&format!("⚠️ {}", resp.message), 5000);
                    }
                }
            }
        });
    }

    fn open_system_mixer(self: &Rc<Self>) {
        let candidates: &[(&str, &[&str])] = &[
            ("pavucontrol", &[]),
            ("kcmshell6", &["kcm_pulseaudio"]),
            ("gnome-control-center", &["sound"]),
        ];
        for (bin, args) in candidates {
            if Command::new(bin)
                .args(*args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok()
            {
                return;
            }
        }
        let alert = AlertDialog::builder()
            .message("Mixer audio")
            .detail("Nessun mixer grafico rilevato (pavucontrol / kcmshell6 / gnome-control-center).")
            .buttons(["OK"])
            .modal(true)
            .build();
        alert.show(Some(&self.window));
    }

    fn trigger_udev_install(self: &Rc<Self>) {
        let alert = AlertDialog::builder()
            .message("Regole udev")
            .detail("Verrà richiesta l'autenticazione per verificare/ricaricare le regole udev hardware.\nProcedere?")
            .buttons(["Annulla", "Procedi"])
            .cancel_button(0)
            .default_button(1)
            .modal(true)
            .build();

        let app_c = Rc::clone(self);
        alert.choose(Some(&self.window), None::<&gtk4::gio::Cancellable>, move |res| {
            if matches!(res, Ok(1)) {
                let script = ["/usr/share/gear-manager/install-udev.sh", "install-udev.sh"]
                    .into_iter()
                    .find(|p| Path::new(p).exists());

                let spawned = if let Some(s) = script {
                    Command::new("pkexec")
                        .args(["bash", s])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                } else {
                    Command::new("pkexec")
                        .args(["gear-ctl", "permissions", "--install"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                };

                if spawned.is_ok() {
                    app_c.show_status("Verifica regole udev avviata...", 4000);
                } else {
                    app_c.show_status("❌ Impossibile eseguire pkexec.", 5000);
                }
            }
        });
    }
}

fn build_ui(app: &Application) {
    // If window is already open, raise it instead of creating a duplicate
    if let Some(win) = app.active_window() {
        win.present();
        return;
    }

    // Add local assets/ fallback to icon theme search path for dev runs
    if let Some(display) = gdk::Display::default() {
        let theme = gtk4::IconTheme::for_display(&display);
        if Path::new("assets/icon.svg").exists() {
            theme.add_search_path("assets");
        }
    }
    Window::set_default_icon_name("gear-manager");

    // Start/connect to background Rust daemon and fetch authoritative config + summary
    let daemon_connected = ensure_daemon_running(2500);
    let mut initial_cfg = load_config();
    let mut initial_summary = None;
    let mut connected_ok = daemon_connected;
    if daemon_connected {
        if let Ok(resp) = send_request(&IpcRequest::GetConfig) {
            connected_ok = true;
            if let Some(cfg) = resp.config {
                initial_cfg = cfg;
            }
            initial_summary = resp.summary;
        }
    }

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Gear Manager")
        .default_width(700)
        .default_height(750)
        .build();
    window.set_size_request(640, 620);

    let root = GtkBox::new(Orientation::Vertical, 10);
    root.set_margin_top(12);
    root.set_margin_bottom(10);
    root.set_margin_start(12);
    root.set_margin_end(12);

    // =========================================================================
    // 1. Overview Section
    // =========================================================================
    let frame_overview = Frame::new(Some("Periferiche Gestite (Stato Batteria)"));
    let ov_box = GtkBox::new(Orientation::Vertical, 8);
    ov_box.set_margin_top(8);
    ov_box.set_margin_bottom(10);
    ov_box.set_margin_start(10);
    ov_box.set_margin_end(10);

    let grid = Grid::new();
    grid.set_row_spacing(7);
    grid.set_column_spacing(12);

    let h_dev = Label::new(None);
    h_dev.set_markup("<b>Periferica</b>");
    h_dev.set_halign(Align::Start);
    let h_bat = Label::new(None);
    h_bat.set_markup("<b>Livello Batteria</b>");
    h_bat.set_halign(Align::Start);
    let h_stat = Label::new(None);
    h_stat.set_markup("<b>Stato</b>");
    h_stat.set_halign(Align::Start);
    grid.attach(&h_dev, 0, 0, 1, 1);
    grid.attach(&h_bat, 1, 0, 1, 1);
    grid.attach(&h_stat, 2, 0, 1, 1);

    let make_pbar = || {
        let pb = ProgressBar::new();
        pb.set_show_text(true);
        pb.set_text(Some("--"));
        pb.set_hexpand(true);
        pb.set_valign(Align::Center);
        pb.set_size_request(150, -1);
        pb
    };

    let chk_kb = CheckButton::with_label("⌨️ Logitech G515 TKL");
    chk_kb.set_tooltip_text(Some("Abilita o disabilita il monitoraggio della tastiera nel tray"));
    let pbar_kb = make_pbar();
    let lbl_kb_status = Label::new(Some("Ricerca..."));
    lbl_kb_status.set_halign(Align::Start);
    grid.attach(&chk_kb, 0, 1, 1, 1);
    grid.attach(&pbar_kb, 1, 1, 1, 1);
    grid.attach(&lbl_kb_status, 2, 1, 1, 1);

    let chk_mouse = CheckButton::with_label("🖱️ Razer DeathAdder V3");
    chk_mouse.set_tooltip_text(Some("Abilita o disabilita il monitoraggio del mouse nel tray"));
    let pbar_mouse = make_pbar();
    let lbl_mouse_status = Label::new(Some("Ricerca..."));
    lbl_mouse_status.set_halign(Align::Start);
    grid.attach(&chk_mouse, 0, 2, 1, 1);
    grid.attach(&pbar_mouse, 1, 2, 1, 1);
    grid.attach(&lbl_mouse_status, 2, 2, 1, 1);

    let chk_hs = CheckButton::with_label("🎧 Razer BlackShark V2");
    chk_hs.set_tooltip_text(Some("Abilita o disabilita il monitoraggio delle cuffie nel tray"));
    let pbar_hs = make_pbar();
    let lbl_hs_status = Label::new(Some("Ricerca..."));
    lbl_hs_status.set_halign(Align::Start);
    grid.attach(&chk_hs, 0, 3, 1, 1);
    grid.attach(&pbar_hs, 1, 3, 1, 1);
    grid.attach(&lbl_hs_status, 2, 3, 1, 1);

    ov_box.append(&grid);

    let btn_refresh = Button::with_label("Aggiorna Stato Periferiche");
    btn_refresh.set_height_request(30);
    ov_box.append(&btn_refresh);
    frame_overview.set_child(Some(&ov_box));
    root.append(&frame_overview);

    // =========================================================================
    // 2. Quick Profiles Bar
    // =========================================================================
    let frame_prof = Frame::new(Some("Profili Rapidi (Tastiera + Mouse)"));
    let prof_row = GtkBox::new(Orientation::Horizontal, 8);
    prof_row.set_margin_top(8);
    prof_row.set_margin_bottom(8);
    prof_row.set_margin_start(10);
    prof_row.set_margin_end(10);

    let dd_profiles = DropDown::new(Some(StringList::new(&[])), gtk4::Expression::NONE);
    dd_profiles.set_hexpand(true);
    dd_profiles.set_height_request(30);
    dd_profiles.set_tooltip_text(Some("Seleziona un profilo salvato da applicare o eliminare"));
    prof_row.append(&dd_profiles);

    let btn_prof_apply = Button::with_label("Applica Profilo");
    btn_prof_apply.set_height_request(30);
    prof_row.append(&btn_prof_apply);

    let btn_prof_save = Button::with_label("Salva Corrente...");
    btn_prof_save.set_height_request(30);
    prof_row.append(&btn_prof_save);

    let btn_prof_delete = Button::with_label("Elimina");
    btn_prof_delete.set_height_request(30);
    prof_row.append(&btn_prof_delete);

    frame_prof.set_child(Some(&prof_row));
    root.append(&frame_prof);

    // =========================================================================
    // 3. Notebook Tabs
    // =========================================================================
    let notebook = Notebook::new();
    notebook.set_vexpand(true);

    // --- Tab 1: Keyboard (G515) ---
    let kb_tab = GtkBox::new(Orientation::Vertical, 10);
    kb_tab.set_margin_top(10);
    kb_tab.set_margin_bottom(10);
    kb_tab.set_margin_start(10);
    kb_tab.set_margin_end(10);

    let kb_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .vexpand(true)
        .build();

    let kb_form = GtkBox::new(Orientation::Vertical, 9);
    kb_form.set_margin_end(6);

    // Effect dropdown
    let eff_labels: Vec<&str> = KEYBOARD_EFFECTS.iter().map(|(_, l)| *l).collect();
    let dd_kb_effect = DropDown::from_strings(&eff_labels);
    dd_kb_effect.set_height_request(30);
    kb_form.append(&make_form_row(&form_row_label("Effetto:"), &dd_kb_effect));

    // Base color row
    let color_box = GtkBox::new(Orientation::Horizontal, 8);
    let base_dlg = ColorDialog::builder()
        .title("Scegli Colore Base LED")
        .with_alpha(false)
        .build();
    let btn_kb_color = ColorDialogButton::new(Some(base_dlg));
    btn_kb_color.set_height_request(30);
    let entry_kb_hex = Entry::new();
    entry_kb_hex.set_max_length(7);
    entry_kb_hex.set_width_chars(9);
    entry_kb_hex.set_text("#00B8FC");
    entry_kb_hex.set_height_request(30);
    color_box.append(&btn_kb_color);
    color_box.append(&entry_kb_hex);
    let row_kb_color = make_form_row(&form_row_label("Colore Base:"), &color_box);
    kb_form.append(&row_kb_color);

    // Base presets row
    let presets_box = GtkBox::new(Orientation::Horizontal, 6);
    let mut base_preset_btns: Vec<(Button, &'static str)> = Vec::new();
    for &(hex_val, desc) in BASE_COLOR_PRESETS {
        let btn = make_swatch_button(hex_val, &format!("{hex_val} — {desc}"));
        presets_box.append(&btn);
        base_preset_btns.push((btn, hex_val));
    }
    let row_kb_presets = make_form_row(&form_row_label("Preset Base:"), &presets_box);
    kb_form.append(&row_kb_presets);

    // Reactive / Ripple color row
    let react_color_box = GtkBox::new(Orientation::Horizontal, 8);
    let react_dlg = ColorDialog::builder()
        .title("Scegli Colore al Tocco / Onda")
        .with_alpha(false)
        .build();
    let btn_kb_react_color = ColorDialogButton::new(Some(react_dlg));
    btn_kb_react_color.set_height_request(30);
    let entry_kb_react_hex = Entry::new();
    entry_kb_react_hex.set_max_length(7);
    entry_kb_react_hex.set_width_chars(9);
    entry_kb_react_hex.set_text("#FF8800");
    entry_kb_react_hex.set_height_request(30);
    react_color_box.append(&btn_kb_react_color);
    react_color_box.append(&entry_kb_react_hex);
    let lbl_kb_react_color = form_row_label("Colore al Tocco:");
    let row_kb_react_color = make_form_row(&lbl_kb_react_color, &react_color_box);
    kb_form.append(&row_kb_react_color);

    // Reactive presets row
    let react_presets_box = GtkBox::new(Orientation::Horizontal, 6);
    let mut react_preset_btns: Vec<(Button, &'static str)> = Vec::new();
    for &(hex_val, desc) in REACTIVE_COLOR_PRESETS {
        let btn = make_swatch_button(hex_val, &format!("{hex_val} — {desc}"));
        react_presets_box.append(&btn);
        react_preset_btns.push((btn, hex_val));
    }
    let row_kb_react_presets = make_form_row(&form_row_label("Preset Tocco:"), &react_presets_box);
    kb_form.append(&row_kb_react_presets);

    // Base brightness
    let bri_box = GtkBox::new(Orientation::Horizontal, 8);
    let scale_kb_bri = Scale::with_range(Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale_kb_bri.set_hexpand(true);
    scale_kb_bri.set_draw_value(false);
    scale_kb_bri.set_value(100.0);
    let lbl_kb_bri_val = Label::new(Some("100%"));
    lbl_kb_bri_val.set_width_chars(5);
    lbl_kb_bri_val.set_xalign(1.0);
    bri_box.append(&scale_kb_bri);
    bri_box.append(&lbl_kb_bri_val);
    let lbl_kb_bri = form_row_label("Luminosità Base:");
    let row_kb_bri = make_form_row(&lbl_kb_bri, &bri_box);
    kb_form.append(&row_kb_bri);

    // Effect / Touch brightness
    let rbri_box = GtkBox::new(Orientation::Horizontal, 8);
    let scale_kb_react_bri = Scale::with_range(Orientation::Horizontal, 1.0, 100.0, 1.0);
    scale_kb_react_bri.set_hexpand(true);
    scale_kb_react_bri.set_draw_value(false);
    scale_kb_react_bri.set_value(100.0);
    scale_kb_react_bri.set_tooltip_text(Some(
        "Luminosità del colore reattivo/onda/heatmap (indipendente dalla base: puoi tenere la base al 0% e il tocco al 100%)",
    ));
    let lbl_kb_react_bri_val = Label::new(Some("100%"));
    lbl_kb_react_bri_val.set_width_chars(5);
    lbl_kb_react_bri_val.set_xalign(1.0);
    rbri_box.append(&scale_kb_react_bri);
    rbri_box.append(&lbl_kb_react_bri_val);
    let row_kb_react_bri = make_form_row(&form_row_label("Luminosità Effetto:"), &rbri_box);
    kb_form.append(&row_kb_react_bri);

    // Fade presets
    let fade_presets_box = GtkBox::new(Orientation::Horizontal, 6);
    let mut fade_preset_btns: Vec<(Button, u64, u64, u64)> = Vec::new();
    for &(label, fi, hold, fo, tip) in FADE_PRESETS {
        let btn = Button::with_label(label);
        btn.set_height_request(28);
        btn.set_tooltip_text(Some(tip));
        fade_presets_box.append(&btn);
        fade_preset_btns.push((btn, fi, hold, fo));
    }
    let row_kb_fade_presets = make_form_row(&form_row_label("Preset Dissolvenza:"), &fade_presets_box);
    kb_form.append(&row_kb_fade_presets);

    // Helper for ms slider + spinbox row
    let make_ms_row = |label: &str, max_ms: f64, step: f64, initial: f64| {
        let hbox = GtkBox::new(Orientation::Horizontal, 8);
        let scale = Scale::with_range(Orientation::Horizontal, 0.0, max_ms, step);
        scale.set_hexpand(true);
        scale.set_draw_value(false);
        scale.set_value(initial);
        let spin = SpinButton::new(Some(&Adjustment::new(initial, 0.0, max_ms, step, step * 2.0, 0.0)), 1.0, 0);
        spin.set_width_chars(6);
        spin.set_height_request(28);
        let lbl_ms = Label::new(Some("ms"));
        hbox.append(&scale);
        hbox.append(&spin);
        hbox.append(&lbl_ms);
        let row = make_form_row(&form_row_label(label), &hbox);
        (row, scale, spin)
    };

    let (row_kb_fade_in, scale_kb_fade_in, spin_kb_fade_in) =
        make_ms_row("Dissolvenza Entrata:", 1500.0, 25.0, 200.0);
    kb_form.append(&row_kb_fade_in);

    let (row_kb_duration, scale_kb_duration, spin_kb_duration) =
        make_ms_row("Permanenza Colore:", 5000.0, 50.0, 400.0);
    kb_form.append(&row_kb_duration);

    let (row_kb_fade_out, scale_kb_fade_out, spin_kb_fade_out) =
        make_ms_row("Dissolvenza Uscita:", 3000.0, 25.0, 550.0);
    kb_form.append(&row_kb_fade_out);

    // Speed
    let spin_kb_speed = SpinButton::new(Some(&Adjustment::new(5.0, 1.0, 10.0, 1.0, 2.0, 0.0)), 1.0, 0);
    spin_kb_speed.set_halign(Align::Start);
    spin_kb_speed.set_height_request(28);
    let lbl_kb_speed = form_row_label("Velocità Effetto (1-10):");
    let row_kb_speed = make_form_row(&lbl_kb_speed, &spin_kb_speed);
    kb_form.append(&row_kb_speed);

    // Wave direction
    let dd_kb_dir = DropDown::from_strings(WAVE_DIRECTIONS);
    dd_kb_dir.set_height_request(30);
    let row_kb_dir = make_form_row(&form_row_label("Direzione Onda:"), &dd_kb_dir);
    kb_form.append(&row_kb_dir);

    kb_scroll.set_child(Some(&kb_form));
    kb_tab.append(&kb_scroll);

    // Fixed action buttons at bottom of Keyboard tab (never squished!)
    let kb_btns = GtkBox::new(Orientation::Horizontal, 8);
    kb_btns.set_homogeneous(true);
    let btn_apply_kb = Button::with_label("Applica alla Tastiera");
    btn_apply_kb.set_height_request(34);
    btn_apply_kb.add_css_class("suggested-action");
    let btn_off_kb = Button::with_label("Spegni LED");
    btn_off_kb.set_height_request(34);
    let btn_save_kb = Button::with_label("Salva come Predefinito");
    btn_save_kb.set_height_request(34);
    kb_btns.append(&btn_apply_kb);
    kb_btns.append(&btn_off_kb);
    kb_btns.append(&btn_save_kb);
    kb_tab.append(&kb_btns);

    notebook.append_page(&kb_tab, Some(&Label::new(Some("⌨️ Tastiera (G515)"))));

    // --- Tab 2: Mouse (DeathAdder V3) ---
    let mouse_tab = GtkBox::new(Orientation::Vertical, 12);
    mouse_tab.set_margin_top(12);
    mouse_tab.set_margin_bottom(12);
    mouse_tab.set_margin_start(12);
    mouse_tab.set_margin_end(12);

    let dpi_box = GtkBox::new(Orientation::Horizontal, 8);
    let scale_dpi = Scale::with_range(Orientation::Horizontal, 100.0, 16000.0, 50.0);
    scale_dpi.set_hexpand(true);
    scale_dpi.set_draw_value(false);
    scale_dpi.set_value(1000.0);
    let spin_dpi = SpinButton::new(
        Some(&Adjustment::new(1000.0, 100.0, 26000.0, 50.0, 200.0, 0.0)),
        1.0,
        0,
    );
    spin_dpi.set_width_chars(7);
    spin_dpi.set_height_request(28);
    let lbl_dpi_unit = Label::new(Some("DPI"));
    dpi_box.append(&scale_dpi);
    dpi_box.append(&spin_dpi);
    dpi_box.append(&lbl_dpi_unit);
    mouse_tab.append(&make_form_row(&form_row_label("Risoluzione DPI:"), &dpi_box));

    let dpi_presets_box = GtkBox::new(Orientation::Horizontal, 6);
    let mut dpi_preset_btns: Vec<(Button, u32)> = Vec::new();
    for &d in MOUSE_DPI_PRESETS {
        let btn = Button::with_label(&format!("{d} DPI"));
        btn.set_height_request(28);
        dpi_presets_box.append(&btn);
        dpi_preset_btns.push((btn, d));
    }
    mouse_tab.append(&make_form_row(&form_row_label("Preset DPI:"), &dpi_presets_box));

    let poll_labels: Vec<&str> = MOUSE_POLL_RATES.iter().map(|(l, _)| *l).collect();
    let dd_poll = DropDown::from_strings(&poll_labels);
    dd_poll.set_selected(2);
    dd_poll.set_height_request(30);
    mouse_tab.append(&make_form_row(&form_row_label("Frequenza Polling:"), &dd_poll));

    let lbl_mouse_backend = Label::new(Some("OpenRazer (via gear-daemon)"));
    lbl_mouse_backend.set_halign(Align::Start);
    mouse_tab.append(&make_form_row(&form_row_label("Stato Driver:"), &lbl_mouse_backend));

    let mouse_spacer = GtkBox::new(Orientation::Vertical, 0);
    mouse_spacer.set_vexpand(true);
    mouse_tab.append(&mouse_spacer);

    let btn_apply_mouse = Button::with_label("Applica Impostazioni Mouse");
    btn_apply_mouse.set_height_request(34);
    btn_apply_mouse.add_css_class("suggested-action");
    mouse_tab.append(&btn_apply_mouse);

    notebook.append_page(&mouse_tab, Some(&Label::new(Some("🖱️ Mouse (DeathAdder V3)"))));

    // --- Tab 3: Headset (BlackShark V2) ---
    let hs_tab = GtkBox::new(Orientation::Vertical, 12);
    hs_tab.set_margin_top(12);
    hs_tab.set_margin_bottom(12);
    hs_tab.set_margin_start(12);
    hs_tab.set_margin_end(12);

    let lbl_hs_driver = Label::new(Some("Protocollo Razer 2.4G / USB-C / Bluetooth + PipeWire"));
    lbl_hs_driver.set_halign(Align::Start);
    hs_tab.append(&make_form_row(&form_row_label("Integrazione:"), &lbl_hs_driver));

    let lbl_hs_bat_detail = Label::new(Some("--"));
    lbl_hs_bat_detail.set_halign(Align::Start);
    hs_tab.append(&make_form_row(&form_row_label("Batteria Cuffie:"), &lbl_hs_bat_detail));

    let lbl_hs_audio = Label::new(Some("Rilevamento PipeWire in corso..."));
    lbl_hs_audio.set_halign(Align::Start);
    hs_tab.append(&make_form_row(&form_row_label("Audio di Sistema:"), &lbl_hs_audio));

    let hs_spacer = GtkBox::new(Orientation::Vertical, 0);
    hs_spacer.set_vexpand(true);
    hs_tab.append(&hs_spacer);

    let btn_mixer = Button::with_label("Apri Controllo Volume (Mixer)");
    btn_mixer.set_height_request(34);
    hs_tab.append(&btn_mixer);

    notebook.append_page(&hs_tab, Some(&Label::new(Some("🎧 Cuffie (BlackShark V2)"))));

    // --- Tab 4: Settings ---
    let set_tab = GtkBox::new(Orientation::Vertical, 12);
    set_tab.set_margin_top(12);
    set_tab.set_margin_bottom(12);
    set_tab.set_margin_start(12);
    set_tab.set_margin_end(12);

    let int_box = GtkBox::new(Orientation::Horizontal, 6);
    let spin_interval = SpinButton::new(Some(&Adjustment::new(5.0, 2.0, 60.0, 1.0, 5.0, 0.0)), 1.0, 0);
    spin_interval.set_height_request(28);
    int_box.append(&spin_interval);
    int_box.append(&Label::new(Some("sec")));
    set_tab.append(&make_form_row(
        &form_row_label("Aggiornamento batteria:"),
        &int_box,
    ));

    let low_bat_box = GtkBox::new(Orientation::Horizontal, 8);
    let chk_low_bat = CheckButton::with_label("Avvisa sotto il");
    let spin_low_bat_threshold =
        SpinButton::new(Some(&Adjustment::new(20.0, 5.0, 50.0, 1.0, 5.0, 0.0)), 1.0, 0);
    spin_low_bat_threshold.set_height_request(28);
    low_bat_box.append(&chk_low_bat);
    low_bat_box.append(&spin_low_bat_threshold);
    low_bat_box.append(&Label::new(Some("%")));
    set_tab.append(&make_form_row(
        &form_row_label("Notifica batteria scarica:"),
        &low_bat_box,
    ));

    let dm_box = GtkBox::new(Orientation::Horizontal, 8);
    let lbl_daemon_status = Label::new(Some("Verifica demone..."));
    lbl_daemon_status.set_halign(Align::Start);
    lbl_daemon_status.set_hexpand(true);
    let btn_reconnect = Button::with_label("Avvia / Riconnetti");
    btn_reconnect.set_height_request(28);
    dm_box.append(&lbl_daemon_status);
    dm_box.append(&btn_reconnect);
    set_tab.append(&make_form_row(&form_row_label("Servizio Background:"), &dm_box));

    let chk_autostart =
        CheckButton::with_label("Avvia automaticamente il demone all'accesso (systemd / XDG)");
    set_tab.append(&chk_autostart);

    let lbl_hint = Label::new(None);
    lbl_hint.set_markup(
        "💡 <b>Architettura 100% Rust Nativo (IPC):</b>\n\
         Il demone <tt>gear-daemon</tt> gestisce tray, batterie, notifiche, profili \
         ed effetti per-tasto in ~5 MB di RAM. Questa interfaccia GTK4 nativa si adatta \
         automaticamente al tema di sistema e libera tutta la RAM alla chiusura.",
    );
    lbl_hint.set_wrap(true);
    lbl_hint.set_halign(Align::Start);
    lbl_hint.set_xalign(0.0);
    set_tab.append(&lbl_hint);

    let set_spacer = GtkBox::new(Orientation::Vertical, 0);
    set_spacer.set_vexpand(true);
    set_tab.append(&set_spacer);

    let btn_udev = Button::with_label("Installa / Verifica Regole udev Hardware");
    btn_udev.set_height_request(34);
    set_tab.append(&btn_udev);

    notebook.append_page(&set_tab, Some(&Label::new(Some("⚙️ Impostazioni"))));

    root.append(&notebook);

    // =========================================================================
    // 4. Status Bar
    // =========================================================================
    let lbl_status = Label::new(Some("Pronto."));
    lbl_status.set_halign(Align::Start);
    lbl_status.set_xalign(0.0);
    lbl_status.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    lbl_status.add_css_class("dim-label");
    root.append(&lbl_status);

    window.set_child(Some(&root));

    // =========================================================================
    // Build Shared App Controller
    // =========================================================================
    let last_active_bri = initial_cfg.g515.brightness.max(1);
    let last_synced_profile = initial_cfg.active_profile.clone();
    let initial_poll_sec = initial_cfg.general.poll_interval_sec.clamp(2, 60);

    let gui = Rc::new(GuiApp {
        window: window.clone(),
        syncing: Cell::new(false),
        state: RefCell::new(GuiState {
            config: initial_cfg,
            last_synced_profile,
            last_active_bri,
            daemon_connected: connected_ok,
            poll_source: None,
            status_clear_source: None,
        }),
        chk_kb: chk_kb.clone(),
        pbar_kb,
        lbl_kb_status,
        chk_mouse: chk_mouse.clone(),
        pbar_mouse,
        lbl_mouse_status,
        chk_hs: chk_hs.clone(),
        pbar_hs,
        lbl_hs_status,
        dd_profiles: dd_profiles.clone(),
        btn_prof_apply: btn_prof_apply.clone(),
        btn_prof_delete: btn_prof_delete.clone(),
        dd_kb_effect: dd_kb_effect.clone(),
        row_kb_color,
        btn_kb_color: btn_kb_color.clone(),
        entry_kb_hex: entry_kb_hex.clone(),
        row_kb_presets,
        row_kb_react_color,
        lbl_kb_react_color,
        btn_kb_react_color: btn_kb_react_color.clone(),
        entry_kb_react_hex: entry_kb_react_hex.clone(),
        row_kb_react_presets,
        row_kb_bri,
        lbl_kb_bri,
        scale_kb_bri: scale_kb_bri.clone(),
        lbl_kb_bri_val: lbl_kb_bri_val.clone(),
        row_kb_react_bri,
        scale_kb_react_bri: scale_kb_react_bri.clone(),
        lbl_kb_react_bri_val: lbl_kb_react_bri_val.clone(),
        row_kb_fade_presets,
        row_kb_fade_in,
        scale_kb_fade_in: scale_kb_fade_in.clone(),
        spin_kb_fade_in: spin_kb_fade_in.clone(),
        row_kb_duration,
        scale_kb_duration: scale_kb_duration.clone(),
        spin_kb_duration: spin_kb_duration.clone(),
        row_kb_fade_out,
        scale_kb_fade_out: scale_kb_fade_out.clone(),
        spin_kb_fade_out: spin_kb_fade_out.clone(),
        row_kb_speed,
        lbl_kb_speed,
        spin_kb_speed: spin_kb_speed.clone(),
        row_kb_dir,
        dd_kb_dir: dd_kb_dir.clone(),
        scale_dpi: scale_dpi.clone(),
        spin_dpi: spin_dpi.clone(),
        dd_poll: dd_poll.clone(),
        lbl_mouse_backend,
        lbl_hs_bat_detail,
        lbl_hs_audio,
        spin_interval: spin_interval.clone(),
        chk_low_bat: chk_low_bat.clone(),
        spin_low_bat_threshold: spin_low_bat_threshold.clone(),
        lbl_daemon_status,
        chk_autostart: chk_autostart.clone(),
        lbl_status,
    });

    // Populate UI from config & initial summary
    gui.load_ui_from_config();
    gui.update_daemon_badge();
    if let Some(ref summary) = initial_summary {
        gui.update_overview(summary);
    }

    // =========================================================================
    // Wire Signals
    // =========================================================================

    // Overview checkboxes
    for (chk, dev_id) in [
        (chk_kb, "logitech_g515"),
        (chk_mouse, "razer_deathadder"),
        (chk_hs, "razer_blackshark"),
    ] {
        let g = Rc::clone(&gui);
        chk.connect_toggled(move |c| {
            if g.syncing.get() {
                return;
            }
            let managed = c.is_active();
            if let Some(resp) = g.ipc_call(&IpcRequest::Manage {
                device_id: dev_id.to_string(),
                state: managed,
            }) {
                if let Some(cfg) = resp.config {
                    g.state.borrow_mut().config = cfg;
                }
            }
            g.show_status(
                &format!(
                    "Periferica {dev_id}: {}.",
                    if managed { "gestita" } else { "non gestita" }
                ),
                4000,
            );
        });
    }

    // Refresh button
    {
        let g = Rc::clone(&gui);
        btn_refresh.connect_clicked(move |_| g.refresh_all_devices(true));
    }

    // Profile buttons
    {
        let g = Rc::clone(&gui);
        btn_prof_apply.connect_clicked(move |_| {
            let Some(name) = g.selected_profile_name() else {
                return;
            };
            if let Some(resp) = g.ipc_call(&IpcRequest::ApplyProfile { name }) {
                if resp.success {
                    if let Some(cfg) = resp.config {
                        let mut st = g.state.borrow_mut();
                        st.last_synced_profile = cfg.active_profile.clone();
                        st.config = cfg;
                    }
                    g.load_ui_from_config();
                    if let Some(ref summary) = resp.summary {
                        g.update_overview(summary);
                    }
                    g.show_status(&format!("🎨 {} ✓", resp.message), 5000);
                } else {
                    g.show_status(&format!("⚠️ {}", resp.message), 5000);
                }
            } else {
                g.show_status("⚠️ gear-daemon non raggiungibile.", 5000);
            }
        });
    }
    {
        let g = Rc::clone(&gui);
        btn_prof_save.connect_clicked(move |_| g.open_save_profile_dialog());
    }
    {
        let g = Rc::clone(&gui);
        btn_prof_delete.connect_clicked(move |_| g.open_delete_profile_dialog());
    }

    // Keyboard effect dropdown
    {
        let g = Rc::clone(&gui);
        dd_kb_effect.connect_selected_notify(move |_| {
            if g.syncing.get() {
                return;
            }
            let eff = g.current_kb_effect_key();
            g.update_kb_rows_visibility(eff);
            if eff != "off" && !is_per_key_effect(eff) && g.scale_kb_bri.value() < 1.0 {
                let restored = g.state.borrow().last_active_bri.max(1);
                g.syncing.set(true);
                g.scale_kb_bri.set_value(restored as f64);
                g.lbl_kb_bri_val.set_text(&format!("{restored}%"));
                g.syncing.set(false);
            }
        });
    }

    // Keyboard base color picker + hex entry + presets
    {
        let g = Rc::clone(&gui);
        btn_kb_color.connect_rgba_notify(move |btn| {
            if g.syncing.get() {
                return;
            }
            let hex = rgba_to_hex(&btn.rgba());
            g.set_kb_color_ui(&hex);
        });
    }
    {
        let g = Rc::clone(&gui);
        entry_kb_hex.connect_changed(move |e| {
            if g.syncing.get() {
                return;
            }
            let txt = e.text().to_string();
            if let Some((r, gr, b)) = parse_hex_rgb(&txt) {
                g.syncing.set(true);
                g.btn_kb_color.set_rgba(&gdk::RGBA::new(
                    r as f32 / 255.0,
                    gr as f32 / 255.0,
                    b as f32 / 255.0,
                    1.0,
                ));
                g.syncing.set(false);
            }
        });
    }
    for (btn, hex_val) in base_preset_btns {
        let g = Rc::clone(&gui);
        btn.connect_clicked(move |_| g.set_kb_color_ui(hex_val));
    }

    // Keyboard reactive color picker + hex entry + presets
    {
        let g = Rc::clone(&gui);
        btn_kb_react_color.connect_rgba_notify(move |btn| {
            if g.syncing.get() {
                return;
            }
            let hex = rgba_to_hex(&btn.rgba());
            g.set_kb_react_color_ui(&hex);
        });
    }
    {
        let g = Rc::clone(&gui);
        entry_kb_react_hex.connect_changed(move |e| {
            if g.syncing.get() {
                return;
            }
            let txt = e.text().to_string();
            if let Some((r, gr, b)) = parse_hex_rgb(&txt) {
                g.syncing.set(true);
                g.btn_kb_react_color.set_rgba(&gdk::RGBA::new(
                    r as f32 / 255.0,
                    gr as f32 / 255.0,
                    b as f32 / 255.0,
                    1.0,
                ));
                g.syncing.set(false);
            }
        });
    }
    for (btn, hex_val) in react_preset_btns {
        let g = Rc::clone(&gui);
        btn.connect_clicked(move |_| g.set_kb_react_color_ui(hex_val));
    }

    // Brightness scales
    {
        let g = Rc::clone(&gui);
        scale_kb_bri.connect_value_changed(move |s| {
            let v = s.value().round().clamp(0.0, 100.0) as u8;
            g.lbl_kb_bri_val.set_text(&format!("{v}%"));
            if v > 0 {
                g.state.borrow_mut().last_active_bri = v;
            }
        });
    }
    {
        let g = Rc::clone(&gui);
        scale_kb_react_bri.connect_value_changed(move |s| {
            let v = s.value().round().clamp(1.0, 100.0) as u8;
            g.lbl_kb_react_bri_val.set_text(&format!("{v}%"));
        });
    }

    // Synced fade sliders & spinbuttons
    for (scale, spin) in [
        (scale_kb_fade_in.clone(), spin_kb_fade_in.clone()),
        (scale_kb_duration.clone(), spin_kb_duration.clone()),
        (scale_kb_fade_out.clone(), spin_kb_fade_out.clone()),
    ] {
        let g1 = Rc::clone(&gui);
        let sp_c = spin.clone();
        scale.connect_value_changed(move |s| {
            if g1.syncing.get() {
                return;
            }
            g1.syncing.set(true);
            sp_c.set_value(s.value().round());
            g1.syncing.set(false);
        });
        let g2 = Rc::clone(&gui);
        let sc_c = scale.clone();
        spin.connect_value_changed(move |sp| {
            if g2.syncing.get() {
                return;
            }
            g2.syncing.set(true);
            sc_c.set_value(sp.value());
            g2.syncing.set(false);
        });
    }

    // Fade preset buttons
    for (btn, fi, hold, fo) in fade_preset_btns {
        let g = Rc::clone(&gui);
        btn.connect_clicked(move |_| {
            g.syncing.set(true);
            g.scale_kb_fade_in.set_value(fi as f64);
            g.spin_kb_fade_in.set_value(fi as f64);
            g.scale_kb_duration.set_value(hold as f64);
            g.spin_kb_duration.set_value(hold as f64);
            g.scale_kb_fade_out.set_value(fo as f64);
            g.spin_kb_fade_out.set_value(fo as f64);
            g.syncing.set(false);
        });
    }

    // Keyboard action buttons
    {
        let g = Rc::clone(&gui);
        btn_apply_kb.connect_clicked(move |_| g.apply_kb_lighting(false));
    }
    {
        let g = Rc::clone(&gui);
        btn_off_kb.connect_clicked(move |_| g.turn_off_kb_lighting());
    }
    {
        let g = Rc::clone(&gui);
        btn_save_kb.connect_clicked(move |_| g.apply_kb_lighting(true));
    }

    // Mouse DPI scale + spinbutton + presets + apply
    {
        let g = Rc::clone(&gui);
        scale_dpi.connect_value_changed(move |s| {
            if g.syncing.get() {
                return;
            }
            g.syncing.set(true);
            g.spin_dpi.set_value(s.value().round());
            g.syncing.set(false);
        });
    }
    {
        let g = Rc::clone(&gui);
        spin_dpi.connect_value_changed(move |sp| {
            if g.syncing.get() {
                return;
            }
            g.syncing.set(true);
            g.scale_dpi.set_value(sp.value().min(16000.0));
            g.syncing.set(false);
        });
    }
    for (btn, val) in dpi_preset_btns {
        let g = Rc::clone(&gui);
        btn.connect_clicked(move |_| {
            g.syncing.set(true);
            g.scale_dpi.set_value(val.min(16000) as f64);
            g.spin_dpi.set_value(val as f64);
            g.syncing.set(false);
        });
    }
    {
        let g = Rc::clone(&gui);
        btn_apply_mouse.connect_clicked(move |_| g.apply_mouse_settings());
    }

    // Headset mixer button
    {
        let g = Rc::clone(&gui);
        btn_mixer.connect_clicked(move |_| g.open_system_mixer());
    }

    // Settings controls
    {
        let g = Rc::clone(&gui);
        spin_interval.connect_value_changed(move |sp| {
            if g.syncing.get() {
                return;
            }
            let val = sp.value().round().clamp(2.0, 60.0) as u64;
            g.restart_poll_timer(val);
            if let Some(resp) = g.ipc_call(&IpcRequest::UpdateGeneral {
                poll_interval_sec: Some(val),
                autostart: None,
                low_battery_notify: None,
                low_battery_threshold: None,
            }) {
                if let Some(cfg) = resp.config {
                    g.state.borrow_mut().config = cfg;
                }
            }
        });
    }
    {
        let g = Rc::clone(&gui);
        chk_low_bat.connect_toggled(move |c| {
            if g.syncing.get() {
                return;
            }
            let checked = c.is_active();
            g.spin_low_bat_threshold.set_sensitive(checked);
            if let Some(resp) = g.ipc_call(&IpcRequest::UpdateGeneral {
                poll_interval_sec: None,
                autostart: None,
                low_battery_notify: Some(checked),
                low_battery_threshold: None,
            }) {
                if let Some(cfg) = resp.config {
                    g.state.borrow_mut().config = cfg;
                }
            }
            g.show_status(
                if checked {
                    "Notifiche batteria scarica abilitate ✓"
                } else {
                    "Notifiche batteria scarica disabilitate."
                },
                3500,
            );
        });
    }
    {
        let g = Rc::clone(&gui);
        spin_low_bat_threshold.connect_value_changed(move |sp| {
            if g.syncing.get() {
                return;
            }
            let val = sp.value().round().clamp(5.0, 50.0) as u8;
            if let Some(resp) = g.ipc_call(&IpcRequest::UpdateGeneral {
                poll_interval_sec: None,
                autostart: None,
                low_battery_notify: None,
                low_battery_threshold: Some(val),
            }) {
                if let Some(cfg) = resp.config {
                    g.state.borrow_mut().config = cfg;
                }
            }
        });
    }
    {
        let g = Rc::clone(&gui);
        chk_autostart.connect_toggled(move |c| {
            if g.syncing.get() {
                return;
            }
            let checked = c.is_active();
            set_autostart_enabled(checked);
            if let Some(resp) = g.ipc_call(&IpcRequest::UpdateGeneral {
                poll_interval_sec: None,
                autostart: Some(checked),
                low_battery_notify: None,
                low_battery_threshold: None,
            }) {
                if let Some(cfg) = resp.config {
                    g.state.borrow_mut().config = cfg;
                }
            }
            g.show_status(
                if checked {
                    "Autostart abilitato ✓"
                } else {
                    "Autostart disabilitato."
                },
                4000,
            );
        });
    }
    {
        let g = Rc::clone(&gui);
        btn_reconnect.connect_clicked(move |_| {
            let ok = ensure_daemon_running(3000);
            g.state.borrow_mut().daemon_connected = ok;
            g.update_daemon_badge();
            if ok {
                g.refresh_all_devices(true);
                g.show_status("✅ Connesso a gear-daemon.", 4000);
            } else {
                g.show_status("❌ Impossibile avviare gear-daemon.", 5000);
            }
        });
    }
    {
        let g = Rc::clone(&gui);
        btn_udev.connect_clicked(move |_| g.trigger_udev_install());
    }

    // Cleanly stop timers when window closes so Rc drops cleanly
    {
        let g = Rc::clone(&gui);
        window.connect_close_request(move |_| {
            let mut st = g.state.borrow_mut();
            if let Some(id) = st.poll_source.take() {
                id.remove();
            }
            if let Some(id) = st.status_clear_source.take() {
                id.remove();
            }
            glib::Propagation::Proceed
        });
    }

    // Start background polling timer & trigger immediate refresh if summary was absent
    gui.restart_poll_timer(initial_poll_sec);
    if initial_summary.is_none() {
        gui.refresh_all_devices(false);
    }

    window.present();
}

fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("gear-gui {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}
