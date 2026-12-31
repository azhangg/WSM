//! Ambient animation scheduler + one-shot CRT pulse state.
//!
//! The ambient pool contains only local glitch and data-readout effects.
//! Floating neon/hologram orbs were removed by request. Scanline / CRT pulses
//! are explicitly triggered by big-title changes or system events and never loop.

use crate::theme::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientKind {
    Glitch,
    DataReadout,
}

impl AmbientKind {
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "glitch" => Some(Self::Glitch),
            "data" | "readout" => Some(Self::DataReadout),
            _ => None,
        }
    }
}

/// One live ambient effect. `x`/`y` are the effect center in logical pixels,
/// `w`/`h` the footprint; `color` indexes the neon palette (0 cyan, 1 magenta,
/// 2 violet, 3 acid green).
#[derive(Clone, Copy, Debug)]
pub struct AmbientEvent {
    pub kind: AmbientKind,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub age: f32,
    pub dur: f32,
    pub color: u8,
    pub seed: u32,
}

impl AmbientEvent {
    pub fn progress(&self) -> f32 {
        if self.dur <= 0.0 {
            1.0
        } else {
            (self.age / self.dur).clamp(0.0, 1.0)
        }
    }
    /// Fade-in / fade-out envelope (0..1).
    pub fn envelope(&self) -> f32 {
        let p = self.progress();
        (p * std::f32::consts::PI).sin().clamp(0.0, 1.0).powf(0.6)
    }
}

/// Playable content area (main pane) as (x, y, w, h).
pub fn content_area(vw: f32, vh: f32) -> (f32, f32, f32, f32) {
    let x = SIDEBAR_W + 28.0;
    let w = (vw - SIDEBAR_W - 56.0).max(160.0);
    let y = TITLEBAR_H + 54.0;
    let h = (vh - TITLEBAR_H - STATUSBAR_H - 108.0).max(120.0);
    (x, y, w, h)
}

pub struct AmbientState {
    rng: u64,
    next_in: f32,
    pub events: Vec<AmbientEvent>,
    last_kind: u8,
    forced: Option<AmbientKind>,
}

impl AmbientState {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: seed | 1,
            next_in: 1.45,
            events: Vec::new(),
            last_kind: 255,
            forced: None,
        }
    }

    pub fn set_forced(&mut self, kind: Option<AmbientKind>) {
        self.forced = kind;
        if kind.is_some() {
            self.next_in = 0.25;
            self.events.clear();
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn rand01(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / ((1u64 << 24) as f32)
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.rand01()
    }

    fn pick_kind(&mut self) -> AmbientKind {
        for _ in 0..8 {
            let r = self.range(0.0, 100.0);
            let kind = if r < 48.0 { AmbientKind::Glitch } else { AmbientKind::DataReadout };
            if kind as u8 != self.last_kind {
                return kind;
            }
        }
        if self.last_kind != AmbientKind::Glitch as u8 {
            AmbientKind::Glitch
        } else {
            AmbientKind::DataReadout
        }
    }

    fn pick_color(&mut self, kind: AmbientKind) -> u8 {
        match kind {
            AmbientKind::Glitch => [0u8, 1, 1, 2][(self.next_u64() % 4) as usize],
            AmbientKind::DataReadout => [0u8, 0, 2, 2, 3][(self.next_u64() % 5) as usize],
        }
    }

    fn spawn(&mut self, kind: AmbientKind, area: (f32, f32, f32, f32), forced: bool) -> AmbientEvent {
        let (ax, ay, aw, ah) = area;
        let (w, h, dur) = match kind {
            AmbientKind::Glitch => (self.range(160.0, 320.0), self.range(32.0, 76.0), self.range(0.20, 0.34)),
            AmbientKind::DataReadout => (self.range(196.0, 252.0), self.range(48.0, 60.0), self.range(1.4, 1.95)),
        };
        let (w, h, dur) = if forced { (w.max(220.0).min(aw * 0.5), h.max(72.0), 3.2) } else { (w, h, dur) };
        let mx = (aw * 0.5).max(20.0);
        let my = (ah * 0.5).max(20.0);
        let min_y = ay + (h * 0.5 + 12.0).min(my * 0.7);
        let max_y = (ay + ah - (h * 0.5 + 12.0)).max(min_y);
        let margin_x = (w * 0.5 + 14.0).min(mx * 0.75);
        let min_x = ax + margin_x;
        let max_x = (ax + aw - margin_x).max(min_x);
        let x = if forced { ax + aw * 0.56 } else { self.range(min_x, max_x) };
        let y = if forced { ay + ah * 0.44 } else { self.range(min_y, max_y) };
        let color = self.pick_color(kind);
        self.last_kind = kind as u8;
        AmbientEvent {
            kind,
            x,
            y,
            w,
            h,
            age: 0.0,
            dur,
            color,
            seed: (self.next_u64() & 0xFFFF_FFFF) as u32,
        }
    }

    /// Advance live events and maybe spawn new ones. Returns the events spawned
    /// this frame so callers can kick particle bursts / bloom pulses.
    pub fn tick(&mut self, dt: f32, area: Option<(f32, f32, f32, f32)>, _now: f32) -> Vec<AmbientEvent> {
        for e in &mut self.events {
            e.age += dt;
        }
        self.events.retain(|e| e.age < e.dur);
        let mut spawned: Vec<AmbientEvent> = Vec::new();
        if let Some(force) = self.forced {
            self.next_in -= dt;
            if self.next_in <= 0.0 && self.events.is_empty() {
                let a = area.unwrap_or((260.0, 120.0, 1000.0, 600.0));
                let ev = self.spawn(force, a, true);
                self.events.push(ev);
                spawned.push(ev);
                self.next_in = 1.0e9;
            }
            return spawned;
        }
        let Some(area) = area else {
            return spawned;
        };
        self.next_in -= dt;
        if self.next_in <= 0.0 {
            if self.events.len() < 3 {
                let kind = self.pick_kind();
                let ev = self.spawn(kind, area, false);
                self.events.push(ev);
                spawned.push(ev);
                // Occasionally pair two events for a livelier beat.
                if self.events.len() < 2 && self.rand01() < 0.16 {
                    let kind2 = self.pick_kind();
                    let mut ev2 = self.spawn(kind2, area, false);
                    ev2.age = 0.0;
                    self.events.push(ev2);
                    spawned.push(ev2);
                }
            }
            self.next_in = self.range(2.2, 5.5);
        }
        spawned
    }
}

/// One-shot CRT / scanline pulse. Triggered only by big-title changes or
/// system events; never part of the ambient scheduler.
#[derive(Clone, Copy, Debug, Default)]
pub struct CrtPulse {
    pub elapsed: f32,
    pub dur: f32,
    pub intensity: f32,
    pub seed: f32,
}

impl CrtPulse {
    pub fn active(&self) -> bool {
        self.dur > 0.0 && self.elapsed < self.dur && self.intensity > 0.0
    }
    pub fn progress(&self) -> f32 {
        if self.dur <= 0.0 {
            1.0
        } else {
            (self.elapsed / self.dur).clamp(0.0, 1.0)
        }
    }
    /// Remaining strength (0..1) used to de-duplicate rapid events.
    pub fn remaining(&self) -> f32 {
        if self.active() {
            let p = self.progress();
            self.intensity * (p * std::f32::consts::PI).sin().clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
    pub fn trigger(&mut self, dur: f32, intensity: f32, seed: f32) {
        let intensity = intensity.clamp(0.0, 1.0);
        if !self.active() || intensity >= self.remaining() {
            self.elapsed = 0.0;
            self.dur = dur.max(0.05);
            self.intensity = intensity;
            self.seed = seed;
        }
    }
    pub fn tick(&mut self, dt: f32) {
        if self.dur > 0.0 {
            self.elapsed += dt;
            if self.elapsed >= self.dur {
                self.elapsed = 0.0;
                self.dur = 0.0;
                self.intensity = 0.0;
            }
        }
    }
    /// Envelope * intensity, 0 at start/end, peaks in the middle.
    pub fn envelope(&self) -> f32 {
        if !self.active() {
            return 0.0;
        }
        let p = self.progress();
        (p * std::f32::consts::PI).sin().clamp(0.0, 1.0).powf(0.55) * self.intensity
    }
}

pub fn seed_from_time() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambient_spawns_within_area_and_expires() {
        let mut st = AmbientState::new(42);
        let area = (300.0, 100.0, 1000.0, 700.0);
        let mut spawned = 0;
        for _ in 0..6000 {
            let evs = st.tick(1.0 / 60.0, Some(area), 0.0);
            for e in evs {
                spawned += 1;
                assert!(e.x > area.0 && e.x < area.0 + area.2, "x in area: {}", e.x);
                assert!(e.y > area.1 && e.y < area.1 + area.3, "y in area: {}", e.y);
                assert!(e.dur > 0.0);
                assert!(st.forced.is_none());
            }
            assert!(st.events.len() <= 3);
        }
        assert!(spawned > 10, "ambient should keep spawning, got {spawned}");
    }

    #[test]
    fn crt_pulse_is_one_shot() {
        let mut p = CrtPulse::default();
        assert!(!p.active());
        p.trigger(0.3, 0.8, 1.0);
        assert!(p.active());
        assert!(p.envelope() <= 0.8 + 1e-4);
        for _ in 0..30 {
            p.tick(1.0 / 60.0);
        }
        assert!(!p.active());
        assert_eq!(p.envelope(), 0.0);
    }

    #[test]
    fn orb_effects_are_not_in_the_pool() {
        assert!(AmbientKind::from_name("neon").is_none());
        assert!(AmbientKind::from_name("holo").is_none());
        let mut st = AmbientState::new(99);
        let area = (300.0, 100.0, 1000.0, 700.0);
        for _ in 0..12000 {
            for e in st.tick(1.0 / 60.0, Some(area), 0.0) {
                assert!(matches!(e.kind, AmbientKind::Glitch | AmbientKind::DataReadout));
            }
        }
    }

    #[test]
    fn forced_ambient_spawns_once() {
        let mut st = AmbientState::new(7);
        st.set_forced(Some(AmbientKind::Glitch));
        let area = (300.0, 100.0, 1000.0, 700.0);
        let mut evs = Vec::new();
        for _ in 0..120 {
            evs.extend(st.tick(1.0 / 60.0, Some(area), 0.0));
        }
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, AmbientKind::Glitch);
    }
}
