use std::collections::{HashMap, VecDeque};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PerKeyMode {
    Reactive,
    ReactiveRainbow,
    Ripple,
    Heatmap,
}

pub fn parse_per_key_mode(eff: &str) -> Option<PerKeyMode> {
    match eff.to_lowercase().as_str() {
        "reactive" | "reattivo" | "echopress" => Some(PerKeyMode::Reactive),
        "reactive_rainbow" | "rainbow_reactive" | "arcobaleno_reattivo" | "random" => {
            Some(PerKeyMode::ReactiveRainbow)
        }
        "ripple" | "onda_tocco" => Some(PerKeyMode::Ripple),
        "heatmap" | "mappa_termica" => Some(PerKeyMode::Heatmap),
        _ => None,
    }
}

pub fn is_per_key_effect(eff: &str) -> bool {
    parse_per_key_mode(eff).is_some()
}

#[derive(Clone, Debug)]
pub struct PerKeyParams {
    pub mode: PerKeyMode,
    pub base_rgb_raw: (u8, u8, u8),
    pub react_rgb_raw: (u8, u8, u8),
    pub hold_ms: u64,
    pub fade_in_ms: u64,
    pub fade_out_ms: u64,
    pub base_brightness: u8,
    pub react_brightness: u8,
    pub speed: u8,
}

/// Perceptually smooth RGB interpolation for physical PWM LEDs (gamma = 2.2).
/// Converts endpoints to perceived brightness (c^(1/2.2)), interpolates smoothly,
/// and maps back to LED PWM duty cycle (v^2.2) so low-end transitions never jump or snap.
pub fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    const GAMMA: f32 = 2.2;
    const INV_GAMMA: f32 = 1.0 / GAMMA;
    let t = t.clamp(0.0, 1.0);
    let blend_ch = |ca: u8, cb: u8| -> u8 {
        if ca == cb {
            return ca;
        }
        let va = (ca as f32 / 255.0).powf(INV_GAMMA);
        let vb = (cb as f32 / 255.0).powf(INV_GAMMA);
        let v = (va + (vb - va) * t).clamp(0.0, 1.0);
        (v.powf(GAMMA) * 255.0).round() as u8
    };
    (blend_ch(a.0, b.0), blend_ch(a.1, b.1), blend_ch(a.2, b.2))
}

fn scale_rgb(rgb: (u8, u8, u8), pct: u8) -> (u8, u8, u8) {
    let m = (pct as f32 / 100.0).clamp(0.0, 1.0);
    (
        (rgb.0 as f32 * m).round() as u8,
        (rgb.1 as f32 * m).round() as u8,
        (rgb.2 as f32 * m).round() as u8,
    )
}

fn color_diff(a: (u8, u8, u8), b: (u8, u8, u8)) -> u8 {
    a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)).max(a.2.abs_diff(b.2))
}

fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = ((h_deg % 360.0) + 360.0) % 360.0;
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

fn heatmap_color(heat: f32, base_rgb: (u8, u8, u8), react_brightness: u8) -> (u8, u8, u8) {
    let h = heat.clamp(0.0, 1.0);
    if h <= 0.008 {
        return base_rgb;
    }
    let stops: [(f32, (u8, u8, u8)); 5] = [
        (0.00, base_rgb),
        (0.25, scale_rgb((0, 210, 240), react_brightness)),
        (0.50, scale_rgb((0, 235, 50), react_brightness)),
        (0.75, scale_rgb((255, 220, 0), react_brightness)),
        (1.00, scale_rgb((255, 25, 0), react_brightness)),
    ];
    for w in stops.windows(2) {
        let (h0, c0) = w[0];
        let (h1, c1) = w[1];
        if h <= h1 {
            let t = if h1 > h0 { (h - h0) / (h1 - h0) } else { 1.0 };
            return lerp_rgb(c0, c1, t);
        }
    }
    stops[4].1
}

/// Physical (x, y) coordinates in key-cap units on the Logitech G515 TKL
/// (indexed by Logitech 0x8081 wire LED ID = USB HID usage - 0x03, modifiers 0x68..=0x6F).
pub fn key_coords(wid: u8) -> Option<(f32, f32)> {
    let c = match wid {
        // Row 0: Function row (y = 0.0)
        0x26 => (0.0, 0.0),   // Esc (0x29 - 3)
        0x37 => (2.0, 0.0),   // F1 (0x3A - 3)
        0x38 => (3.0, 0.0),   // F2
        0x39 => (4.0, 0.0),   // F3
        0x3A => (5.0, 0.0),   // F4
        0x3B => (6.5, 0.0),   // F5
        0x3C => (7.5, 0.0),   // F6
        0x3D => (8.5, 0.0),   // F7
        0x3E => (9.5, 0.0),   // F8
        0x3F => (11.0, 0.0),  // F9
        0x40 => (12.0, 0.0),  // F10
        0x41 => (13.0, 0.0),  // F11
        0x42 => (14.0, 0.0),  // F12
        0x43 => (15.5, 0.0),  // PrtSc
        0x44 => (16.5, 0.0),  // ScrLk
        0x45 => (17.5, 0.0),  // Pause

        // Row 1: Number row (y = 1.2)
        0x32 => (0.0, 1.2),   // ` / \
        0x1B => (1.0, 1.2),   // 1
        0x1C => (2.0, 1.2),   // 2
        0x1D => (3.0, 1.2),   // 3
        0x1E => (4.0, 1.2),   // 4
        0x1F => (5.0, 1.2),   // 5
        0x20 => (6.0, 1.2),   // 6
        0x21 => (7.0, 1.2),   // 7
        0x22 => (8.0, 1.2),   // 8
        0x23 => (9.0, 1.2),   // 9
        0x24 => (10.0, 1.2),  // 0
        0x2A => (11.0, 1.2),  // - / '
        0x2B => (12.0, 1.2),  // = / ì
        0x27 => (13.5, 1.2),  // Backspace
        0x46 => (15.5, 1.2),  // Insert
        0x47 => (16.5, 1.2),  // Home
        0x48 => (17.5, 1.2),  // PgUp

        // Row 2: QWERTY row (y = 2.2)
        0x28 => (0.25, 2.2),  // Tab
        0x11 => (1.5, 2.2),   // Q
        0x17 => (2.5, 2.2),   // W
        0x05 => (3.5, 2.2),   // E
        0x12 => (4.5, 2.2),   // R
        0x14 => (5.5, 2.2),   // T
        0x19 => (6.5, 2.2),   // Y
        0x15 => (7.5, 2.2),   // U
        0x09 => (8.5, 2.2),   // I
        0x0F => (9.5, 2.2),   // O
        0x10 => (10.5, 2.2),  // P
        0x2C => (11.5, 2.2),  // [ / è
        0x2D => (12.5, 2.2),  // ] / +
        0x2E => (13.75, 2.2), // \ (ANSI)
        0x49 => (15.5, 2.2),  // Delete
        0x4A => (16.5, 2.2),  // End
        0x4B => (17.5, 2.2),  // PgDn

        // Row 3: Home row (y = 3.2)
        0x36 => (0.4, 3.2),   // CapsLock
        0x01 => (1.75, 3.2),  // A
        0x13 => (2.75, 3.2),  // S
        0x04 => (3.75, 3.2),  // D
        0x06 => (4.75, 3.2),  // F
        0x07 => (5.75, 3.2),  // G
        0x08 => (6.75, 3.2),  // H
        0x0A => (7.75, 3.2),  // J
        0x0B => (8.75, 3.2),  // K
        0x0C => (9.75, 3.2),  // L
        0x30 => (10.75, 3.2), // ; / ò
        0x31 => (11.75, 3.2), // ' / à
        0x2F => (12.75, 3.2), // ISO # / ù (0x32 - 3)
        0x25 => (13.75, 3.2), // Enter (0x28 - 3)

        // Row 4: Bottom alpha row (y = 4.2)
        0x69 => (0.25, 4.2),  // LShift
        0x61 => (1.25, 4.2),  // ISO <> (0x64 - 3)
        0x1A => (2.25, 4.2),  // Z
        0x18 => (3.25, 4.2),  // X
        0x03 => (4.25, 4.2),  // C
        0x16 => (5.25, 4.2),  // V
        0x02 => (6.25, 4.2),  // B
        0x0E => (7.25, 4.2),  // N
        0x0D => (8.25, 4.2),  // M
        0x33 => (9.25, 4.2),  // ,
        0x34 => (10.25, 4.2), // .
        0x35 => (11.25, 4.2), // / / -
        0x6D => (13.25, 4.2), // RShift
        0x4F => (16.5, 4.2),  // Up Arrow (0x52 - 3)

        // Row 5: Bottom modifier & space row (y = 5.2)
        0x68 => (0.1, 5.2),   // LCtrl
        0x6B => (1.35, 5.2),  // LGui
        0x6A => (2.6, 5.2),   // LAlt
        0x29 => (6.2, 5.2),   // Space (0x2C - 3)
        0x6E => (9.8, 5.2),   // RAlt
        0x6F => (11.0, 5.2),  // RGui / Fn
        0x62 => (12.2, 5.2),  // Menu / Compose (0x65 - 3)
        0x6C => (13.5, 5.2),  // RCtrl
        0x4D => (15.5, 5.2),  // Left Arrow (0x50 - 3)
        0x4E => (16.5, 5.2),  // Down Arrow (0x51 - 3)
        0x4C => (17.5, 5.2),  // Right Arrow (0x4F - 3)
        _ => return None,
    };
    Some(c)
}

#[derive(Clone, Copy)]
enum KeyPhase {
    FadingIn {
        started_at: Instant,
        start_rgb: (u8, u8, u8),
        released: bool,
    },
    Holding {
        released_at: Option<Instant>,
    },
    FadingOut {
        started_at: Instant,
        start_rgb: (u8, u8, u8),
    },
}

#[derive(Clone, Copy)]
struct KeyAnim {
    current_rgb: (u8, u8, u8),
    target_rgb: (u8, u8, u8),
    phase: KeyPhase,
}

#[derive(Clone, Copy)]
struct RippleWave {
    ox: f32,
    oy: f32,
    started_at: Instant,
    color: (u8, u8, u8),
}

pub struct PerKeyEngine {
    pub mode: PerKeyMode,
    pub base_rgb: (u8, u8, u8),
    pub react_rgb: (u8, u8, u8),
    pub react_brightness: u8,
    pub fade_in_ms: u64,
    pub hold_ms: u64,
    pub fade_out_ms: u64,
    pub speed: u8,

    // Per-key reactive / rainbow state
    active_keys: HashMap<u8, KeyAnim>,
    next_hue: f32,

    // Ripple state
    waves: VecDeque<RippleWave>,
    ripple_lit: [bool; 256],

    // Heatmap state
    heat: [f32; 128],
    last_heat_tick: Instant,
}

impl PerKeyEngine {
    pub fn new(params: &PerKeyParams) -> Self {
        let base_rgb = scale_rgb(params.base_rgb_raw, params.base_brightness);
        let react_rgb = scale_rgb(params.react_rgb_raw, params.react_brightness);
        Self {
            mode: params.mode,
            base_rgb,
            react_rgb,
            react_brightness: params.react_brightness,
            fade_in_ms: params.fade_in_ms,
            hold_ms: params.hold_ms,
            fade_out_ms: params.fade_out_ms,
            speed: params.speed.clamp(1, 10),
            active_keys: HashMap::new(),
            next_hue: 0.0,
            waves: VecDeque::new(),
            ripple_lit: [false; 256],
            heat: [0.0; 128],
            last_heat_tick: Instant::now(),
        }
    }

    pub fn on_key_press(&mut self, wid: u8, now: Instant) {
        match self.mode {
            PerKeyMode::Reactive | PerKeyMode::ReactiveRainbow => {
                let target_rgb = if self.mode == PerKeyMode::ReactiveRainbow {
                    let h = self.next_hue;
                    self.next_hue = (self.next_hue + 137.508) % 360.0;
                    hsv_to_rgb(h, 1.0, (self.react_brightness as f32 / 100.0).clamp(0.05, 1.0))
                } else {
                    self.react_rgb
                };

                let cur = self
                    .active_keys
                    .get(&wid)
                    .map(|a| a.current_rgb)
                    .unwrap_or(self.base_rgb);

                let phase = if self.fade_in_ms == 0 {
                    KeyPhase::Holding { released_at: None }
                } else {
                    KeyPhase::FadingIn {
                        started_at: now,
                        start_rgb: cur,
                        released: false,
                    }
                };

                self.active_keys.insert(
                    wid,
                    KeyAnim {
                        current_rgb: if self.fade_in_ms == 0 { target_rgb } else { cur },
                        target_rgb,
                        phase,
                    },
                );
            }
            PerKeyMode::Ripple => {
                let (ox, oy) = key_coords(wid).unwrap_or((8.5, 2.7));
                if self.waves.len() >= 6 {
                    self.waves.pop_front();
                }
                self.waves.push_back(RippleWave {
                    ox,
                    oy,
                    started_at: now,
                    color: self.react_rgb,
                });
            }
            PerKeyMode::Heatmap => {
                let idx = wid as usize;
                if idx < self.heat.len() {
                    self.heat[idx] = (self.heat[idx] + 0.30).min(1.0);
                }
            }
        }
    }

    pub fn on_key_release(&mut self, wid: u8, now: Instant) {
        if !matches!(self.mode, PerKeyMode::Reactive | PerKeyMode::ReactiveRainbow) {
            return;
        }
        if let Some(anim) = self.active_keys.get_mut(&wid) {
            match &mut anim.phase {
                KeyPhase::FadingIn { released, .. } => {
                    *released = true;
                }
                KeyPhase::Holding { released_at } => {
                    if released_at.is_none() {
                        *released_at = Some(now);
                    }
                }
                KeyPhase::FadingOut { .. } => {}
            }
        }
    }

    pub fn is_animating(&self) -> bool {
        match self.mode {
            PerKeyMode::Reactive | PerKeyMode::ReactiveRainbow => self
                .active_keys
                .values()
                .any(|a| !matches!(a.phase, KeyPhase::Holding { released_at: None })),
            PerKeyMode::Ripple => !self.waves.is_empty() || self.ripple_lit.iter().any(|&v| v),
            PerKeyMode::Heatmap => self.heat.iter().any(|&h| h > 0.008),
        }
    }

    /// Compute LED updates for the current frame. Returns `(updates_to_send, finished_keys)`.
    /// Does NOT mutate `last_sent` — caller commits `last_sent` and calls `commit_finished` only on ACK OK!
    pub fn compute_frame(
        &mut self,
        now: Instant,
        last_sent: &[Option<(u8, u8, u8)>; 256],
    ) -> (Vec<(u8, (u8, u8, u8))>, Vec<u8>) {
        match self.mode {
            PerKeyMode::Reactive | PerKeyMode::ReactiveRainbow => {
                self.compute_reactive_frame(now, last_sent)
            }
            PerKeyMode::Ripple => self.compute_ripple_frame(now, last_sent),
            PerKeyMode::Heatmap => self.compute_heatmap_frame(now, last_sent),
        }
    }

    pub fn commit_finished(&mut self, finished_keys: &[u8]) {
        match self.mode {
            PerKeyMode::Reactive | PerKeyMode::ReactiveRainbow => {
                for &wid in finished_keys {
                    self.active_keys.remove(&wid);
                }
            }
            PerKeyMode::Ripple => {
                for &wid in finished_keys {
                    self.ripple_lit[wid as usize] = false;
                }
            }
            PerKeyMode::Heatmap => {}
        }
    }

    fn compute_reactive_frame(
        &mut self,
        now: Instant,
        last_sent: &[Option<(u8, u8, u8)>; 256],
    ) -> (Vec<(u8, (u8, u8, u8))>, Vec<u8>) {
        let mut updates = Vec::new();
        let mut finished = Vec::new();

        for (&wid, anim) in self.active_keys.iter_mut() {
            let target_rgb = anim.target_rgb;
            let color = match anim.phase {
                KeyPhase::FadingIn {
                    started_at,
                    start_rgb,
                    released,
                } => {
                    let elapsed = now.duration_since(started_at).as_millis() as u64;
                    if elapsed >= self.fade_in_ms {
                        anim.phase = if released {
                            if self.hold_ms == 0 {
                                KeyPhase::FadingOut {
                                    started_at: now,
                                    start_rgb: target_rgb,
                                }
                            } else {
                                KeyPhase::Holding {
                                    released_at: Some(now),
                                }
                            }
                        } else {
                            KeyPhase::Holding { released_at: None }
                        };
                        target_rgb
                    } else {
                        let u = (elapsed as f32 / self.fade_in_ms.max(1) as f32).clamp(0.0, 1.0);
                        let t = u * u * (3.0 - 2.0 * u);
                        lerp_rgb(start_rgb, target_rgb, t)
                    }
                }
                KeyPhase::Holding { released_at } => {
                    if let Some(rel) = released_at {
                        if now.duration_since(rel).as_millis() as u64 >= self.hold_ms {
                            if self.fade_out_ms == 0 {
                                finished.push(wid);
                                anim.current_rgb = self.base_rgb;
                                if last_sent[wid as usize] != Some(self.base_rgb) {
                                    updates.push((wid, self.base_rgb));
                                }
                                continue;
                            }
                            anim.phase = KeyPhase::FadingOut {
                                started_at: now,
                                start_rgb: target_rgb,
                            };
                        }
                    }
                    target_rgb
                }
                KeyPhase::FadingOut {
                    started_at,
                    start_rgb,
                } => {
                    let elapsed = now.duration_since(started_at).as_millis() as u64;
                    if elapsed >= self.fade_out_ms {
                        finished.push(wid);
                        self.base_rgb
                    } else {
                        let u = (elapsed as f32 / self.fade_out_ms.max(1) as f32).clamp(0.0, 1.0);
                        let t = u * u * (3.0 - 2.0 * u);
                        lerp_rgb(start_rgb, self.base_rgb, t)
                    }
                }
            };

            anim.current_rgb = color;
            if last_sent[wid as usize] != Some(color) {
                updates.push((wid, color));
            }
        }

        (updates, finished)
    }

    fn compute_ripple_frame(
        &mut self,
        now: Instant,
        last_sent: &[Option<(u8, u8, u8)>; 256],
    ) -> (Vec<(u8, (u8, u8, u8))>, Vec<u8>) {
        let wave_speed = 9.0 + (self.speed as f32) * 2.4; // key-units / sec
        let ring_half_width = 2.4f32;
        let max_radius = 20.5f32;

        // Prune waves that have fully exited the keyboard
        self.waves.retain(|w| {
            let r = now.duration_since(w.started_at).as_secs_f32() * wave_speed;
            r <= max_radius + ring_half_width
        });

        let mut updates = Vec::new();
        let mut finished = Vec::new();

        for wid in 0x01..=0x6Fu8 {
            let Some((kx, ky)) = key_coords(wid) else {
                continue;
            };

            let mut best_intensity = 0.0f32;
            let mut best_color = self.react_rgb;

            for w in &self.waves {
                let radius = now.duration_since(w.started_at).as_secs_f32() * wave_speed;
                let dist = ((kx - w.ox).powi(2) + (ky - w.oy).powi(2)).sqrt();
                let delta = (dist - radius).abs();
                if delta < ring_half_width {
                    let norm = 1.0 - (delta / ring_half_width);
                    let ring = norm * norm * (3.0 - 2.0 * norm);
                    let atten = (1.0 - (radius / max_radius).clamp(0.0, 1.0)).powf(0.55);
                    let intensity = (ring * atten).clamp(0.0, 1.0);
                    if intensity > best_intensity {
                        best_intensity = intensity;
                        best_color = w.color;
                    }
                }
            }

            let target = if best_intensity > 0.02 {
                self.ripple_lit[wid as usize] = true;
                lerp_rgb(self.base_rgb, best_color, best_intensity)
            } else if self.ripple_lit[wid as usize] {
                finished.push(wid);
                self.base_rgb
            } else {
                continue;
            };

            let prev = last_sent[wid as usize];
            let is_base = target == self.base_rgb;
            let should_send = match prev {
                None => true,
                Some(p) if p == target => false,
                Some(_) if is_base => true,
                Some(p) => color_diff(p, target) >= 4,
            };

            if should_send {
                updates.push((wid, target));
            }
        }

        (updates, finished)
    }

    fn compute_heatmap_frame(
        &mut self,
        now: Instant,
        last_sent: &[Option<(u8, u8, u8)>; 256],
    ) -> (Vec<(u8, (u8, u8, u8))>, Vec<u8>) {
        let dt = now.duration_since(self.last_heat_tick).as_secs_f32().clamp(0.0, 1.0);
        self.last_heat_tick = now;

        // Cooling half-life: speed 1 = 50s (slow), speed 5 = 30.8s, speed 10 = 6.8s (fast)
        let halflife_s = (50.0 - (self.speed as f32 - 1.0) * 4.8).max(5.0);
        let decay = 0.5f32.powf(dt / halflife_s);

        let mut updates = Vec::new();
        for wid in 0x01..=0x6Fu8 {
            let idx = wid as usize;
            let h = self.heat[idx];
            if h <= 0.0 && last_sent[idx] == Some(self.base_rgb) {
                continue;
            }
            let new_h = if h * decay < 0.008 { 0.0 } else { h * decay };
            self.heat[idx] = new_h;

            let target = heatmap_color(new_h, self.base_rgb, self.react_brightness);
            let prev = last_sent[idx];
            let should_send = match prev {
                None => true,
                Some(p) if p == target => false,
                Some(_) if new_h == 0.0 => true,
                Some(p) => color_diff(p, target) >= 3,
            };
            if should_send {
                updates.push((wid, target));
            }
        }

        (updates, Vec::new())
    }
}
