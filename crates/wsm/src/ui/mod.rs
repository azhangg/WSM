//! Immediate-mode UI core: draw list, input, text helpers and reusable widgets.
#![allow(dead_code, unused_assignments)]

use std::collections::HashMap;

use crate::fonts::{FontKind, TextSystem};
use crate::gfx::{
    DrawList, SdfInst, SDF_FLAG_ARC, SDF_FLAG_GLOW_BOX, SDF_FLAG_GLOW_RADIAL,
    SDF_FLAG_GRAD_H, SDF_FLAG_GRAD_V, SDF_FLAG_ROT_BOX,
};
use crate::theme::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy)
    }
    pub fn inset_ltrb(&self, l: f32, t: f32, r: f32, b: f32) -> Rect {
        Rect::new(self.x + l, self.y + t, self.w - l - r, self.h - t - b)
    }
    pub fn intersect(&self, o: &Rect) -> Rect {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = self.right().min(o.right());
        let y1 = self.bottom().min(o.bottom());
        if x1 <= x0 || y1 <= y0 {
            Rect::new(x0, y0, 0.0, 0.0)
        } else {
            Rect::new(x0, y0, x1 - x0, y1 - y0)
        }
    }
    pub fn empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
    /// Split off the top `h` pixels.
    pub fn take_top(&mut self, h: f32) -> Rect {
        let r = Rect::new(self.x, self.y, self.w, h);
        self.y += h;
        self.h -= h;
        r
    }
    /// Split off the left `w` pixels.
    pub fn take_left(&mut self, w: f32) -> Rect {
        let r = Rect::new(self.x, self.y, w, self.h);
        self.x += w;
        self.w -= w;
        r
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Key {
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    F5,
    PageUp,
    PageDown,
}

#[derive(Clone, Default)]
pub struct RawInput {
    pub mouse: (f32, f32),
    pub mouse_down: bool,
    pub clicked: bool,
    /// Pointer position at the moment the left button went down.
    pub press_pos: (f32, f32),
    /// Left button release edge for this frame.
    pub released: bool,
    /// 1 = single, 2 = double, 3 = triple click (valid on the press frame).
    pub click_count: u8,
    pub right_clicked: bool,
    pub wheel: f32,
    pub keys: Vec<Key>,
    pub text: String,
    pub ctrl: bool,
    pub shift: bool,
    pub preedit: Option<String>,
}

impl RawInput {
    pub fn end_frame(&mut self) {
        self.clicked = false;
        self.released = false;
        self.click_count = 0;
        self.right_clicked = false;
        self.wheel = 0.0;
        self.keys.clear();
        self.text.clear();
    }
}

#[derive(Clone, Default)]
pub struct EditState {
    pub caret: usize,
    pub sel: Option<usize>,
    pub scroll: f32,
    pub scroll_y: f32,
    pub blink: f32,
    /// True while the pointer is extending a selection started in this field.
    pub dragging: bool,
}

fn byte_of_char(s: &str, char_idx: usize) -> usize {
    s.char_indices().nth(char_idx).map(|(b, _)| b).unwrap_or(s.len())
}

/// Character range selected by a double click at `pos` (an insertion index).
fn word_bounds(chars: &[char], pos: usize) -> (usize, usize) {
    if chars.is_empty() {
        return (0, 0);
    }
    fn class(c: char) -> u8 {
        if c.is_whitespace() {
            0
        } else if c.is_alphanumeric() || c == '_' {
            1
        } else {
            2
        }
    }
    let idx = if pos < chars.len() { pos } else { chars.len() - 1 };
    let cls = class(chars[idx]);
    let mut a = idx;
    while a > 0 && class(chars[a - 1]) == cls {
        a -= 1;
    }
    let mut b = idx + 1;
    while b < chars.len() && class(chars[b]) == cls {
        b += 1;
    }
    (a, b)
}

/// Insertion index for a pointer at `px` given cumulative glyph widths.
/// `base_x` is the x of the text origin with scroll already applied.
fn hit_x(prefix: &[f32], base_x: f32, px: f32) -> usize {
    let n = prefix.len().saturating_sub(1);
    let mut idx = 0usize;
    for i in 0..n {
        let mid = base_x + (prefix[i] + prefix[i + 1]) * 0.5;
        if px >= mid {
            idx = i + 1;
        } else {
            break;
        }
    }
    idx
}

#[derive(Clone, Copy)]
pub struct TextAreaOpts {
    pub placeholder: &'static str,
    pub mono: bool,
}

impl Default for TextAreaOpts {
    fn default() -> Self {
        Self {
            placeholder: "",
            mono: false,
        }
    }
}

#[derive(Clone)]
pub struct ScrollDrag {
    pub id: String,
    pub grab: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Ghost,
    Magenta,
    Danger,
    Subtle,
    Outline,
}

#[derive(Clone, Copy)]
pub struct InputOpts {
    pub placeholder: &'static str,
    pub password: bool,
    pub mono: bool,
}

impl Default for InputOpts {
    fn default() -> Self {
        Self {
            placeholder: "",
            password: false,
            mono: false,
        }
    }
}

/// Stable per-widget phase offset derived from its id.
fn id_hash(id: &str) -> f32 {
    let mut h = 2166136261u32;
    for b in id.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    (h & 0xFFFF) as f32 / 65536.0
}

pub struct Ui<'a> {
    pub dl: &'a mut DrawList,
    pub text: &'a mut TextSystem,
    pub input: &'a RawInput,
    pub vp: (f32, f32),
    pub scale: f32,
    pub dt: f32,
    pub time: f32,
    pub clips: Vec<Rect>,
    pub focus: &'a mut Option<String>,
    pub anims: &'a mut HashMap<String, f32>,
    pub edits: &'a mut HashMap<String, EditState>,
    pub scroll_drag: &'a mut Option<ScrollDrag>,
    pub input_enabled: bool,
    pub focus_clicked: bool,
    /// Set when the focused input consumed a key this frame.
    pub consumed_enter: bool,
}

impl<'a> Ui<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        text: &'a mut TextSystem,
        dl: &'a mut DrawList,
        input: &'a RawInput,
        vp: (f32, f32),
        scale: f32,
        dt: f32,
        time: f32,
        focus: &'a mut Option<String>,
        anims: &'a mut HashMap<String, f32>,
        edits: &'a mut HashMap<String, EditState>,
        scroll_drag: &'a mut Option<ScrollDrag>,
    ) -> Self {
        Self {
            dl,
            text,
            input,
            vp,
            scale,
            dt,
            time,
            clips: Vec::new(),
            focus,
            anims,
            edits,
            scroll_drag,
            input_enabled: true,
            focus_clicked: false,
            consumed_enter: false,
        }
    }

    // ------------------------------------------------------------------
    // clipping
    // ------------------------------------------------------------------
    pub fn clip(&self) -> Rect {
        self.clips.last().copied().unwrap_or(Rect::new(0.0, 0.0, self.vp.0, self.vp.1))
    }
    pub fn push_clip(&mut self, r: Rect) {
        let c = self.clip().intersect(&r);
        self.clips.push(c);
    }
    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }
    /// Switch to a higher render layer (1 = modal, 2 = toasts).
    pub fn set_layer(&mut self, layer: usize) {
        self.dl.set_layer(layer);
    }
    fn clip_arr(&self) -> [f32; 4] {
        let c = self.clip();
        [c.x, c.y, c.w, c.h]
    }

    pub fn hovered(&self, r: Rect) -> bool {
        self.input_enabled && r.contains(self.input.mouse.0, self.input.mouse.1) && self.clip().contains(self.input.mouse.0, self.input.mouse.1)
    }

    pub fn anim(&mut self, key: &str, target: f32) -> f32 {
        let speed = 16.0;
        let v = self.anims.entry(key.to_string()).or_insert(target);
        let k = 1.0 - (-self.dt * speed).exp();
        *v += (target - *v) * k;
        if (*v - target).abs() < 0.002 {
            *v = target;
        }
        *v
    }

    pub fn anim_get(&self, key: &str) -> f32 {
        self.anims.get(key).copied().unwrap_or(0.0)
    }

    /// One-shot interaction pulse: returns remaining strength (1 -> 0) and
    /// resets to 1 when `trigger` is true. Ticked down by dt every call.
    pub fn pulse_key(&mut self, key: &str, trigger: bool, dur: f32) -> f32 {
        let dt = self.dt;
        let v = self.anims.entry(key.to_string()).or_insert(0.0);
        if trigger {
            *v = 1.0;
        }
        let out = *v;
        if *v > 0.0 {
            *v = (*v - dt / dur.max(0.01)).max(0.0);
        }
        out
    }

    // ------------------------------------------------------------------
    // primitives
    // ------------------------------------------------------------------
    fn push_sdf(&mut self, mut inst: SdfInst) {
        let c = self.clip();
        if c.empty() {
            return;
        }
        inst.clip = [c.x, c.y, c.w, c.h];
        self.dl.sdf.push(inst);
    }
    fn push_add(&mut self, mut inst: SdfInst) {
        let c = self.clip();
        if c.empty() {
            return;
        }
        inst.clip = [c.x, c.y, c.w, c.h];
        self.dl.sdf_add.push(inst);
    }

    fn base_inst(rect: Rect, fill: C, radius: f32, flags: u32) -> SdfInst {
        SdfInst {
            rect: [rect.x, rect.y, rect.w, rect.h],
            fill,
            fill2: fill,
            border: [0.0; 4],
            params: [radius, 0.0, 0.0, flags as f32],
            params2: [0.0, 0.0, 0.0, 1.0],
            clip: [0.0; 4],
        }
    }

    pub fn rect(&mut self, r: Rect, color: C, radius: f32) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        self.push_sdf(Self::base_inst(r, color, radius, 0));
    }

    pub fn rect_grad(&mut self, r: Rect, top: C, bottom: C, radius: f32) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let mut i = Self::base_inst(r, top, radius, SDF_FLAG_GRAD_V);
        i.fill2 = bottom;
        self.push_sdf(i);
    }

    pub fn rect_grad_h(&mut self, r: Rect, left: C, right: C, radius: f32) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let mut i = Self::base_inst(r, left, radius, SDF_FLAG_GRAD_H);
        i.fill2 = right;
        self.push_sdf(i);
    }

    pub fn rect_border(&mut self, r: Rect, fill: C, border: C, bw: f32, radius: f32) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let mut i = Self::base_inst(r, fill, radius, 0);
        i.border = border;
        i.params[1] = bw;
        self.push_sdf(i);
    }

    pub fn rect_grad_border(&mut self, r: Rect, top: C, bottom: C, border: C, bw: f32, radius: f32) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let mut i = Self::base_inst(r, top, radius, SDF_FLAG_GRAD_V);
        i.fill2 = bottom;
        i.border = border;
        i.params[1] = bw;
        self.push_sdf(i);
    }

    pub fn glow_box(&mut self, r: Rect, color: C, glow: f32, intensity: f32, radius: f32) {
        let mut i = Self::base_inst(r, alpha(color, 1.0), radius, SDF_FLAG_GLOW_BOX);
        i.fill[3] = color[3];
        i.params[2] = glow;
        i.params2[3] = intensity;
        self.push_add(i);
    }

    pub fn blob(&mut self, r: Rect, color: C, intensity: f32) {
        let mut i = Self::base_inst(r, color, 0.0, SDF_FLAG_GLOW_RADIAL);
        i.params2[3] = intensity;
        self.push_add(i);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, rad: f32, color: C) {
        self.rect(Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0), color, rad);
    }

    pub fn ring(&mut self, cx: f32, cy: f32, rad: f32, thick: f32, color: C) {
        let r = Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0);
        self.rect_border(r, [0.0; 4], color, thick, rad);
    }

    pub fn arc(&mut self, cx: f32, cy: f32, rad: f32, thick: f32, start: f32, end: f32, color: C) {
        let r = Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0);
        let mut i = Self::base_inst(r, color, 0.0, SDF_FLAG_ARC);
        i.params[1] = thick;
        i.params2[1] = start;
        i.params2[2] = end;
        self.push_sdf(i);
    }

    /// Rotated rounded bar: center (cx, cy), length, thickness, angle in radians.
    pub fn line_rot(&mut self, cx: f32, cy: f32, len: f32, thick: f32, rot: f32, color: C) {
        // The quad must cover the rotated bar's axis-aligned bounding box; the
        // real half extents are passed in params2.yz for the SDF test.
        let c = rot.cos().abs();
        let s = rot.sin().abs();
        let hw = len * 0.5;
        let hh = thick * 0.5;
        let ex = hw * c + hh * s;
        let ey = hw * s + hh * c;
        let r = Rect::new(cx - ex, cy - ey, ex * 2.0, ey * 2.0);
        let mut i = Self::base_inst(r, color, thick * 0.5, SDF_FLAG_ROT_BOX);
        i.params2 = [rot, hw, hh, 1.0];
        self.push_sdf(i);
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, thick: f32, color: C) {
        let dx = x2 - x1;
        let dy = y2 - y1;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 0.01 {
            return;
        }
        self.line_rot((x1 + x2) * 0.5, (y1 + y2) * 0.5, len + thick, thick, dy.atan2(dx), color);
    }

    pub fn add_circle_glow(&mut self, cx: f32, cy: f32, rad: f32, color: C, intensity: f32) {
        self.blob(Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0), color, intensity);
    }

    // ------------------------------------------------------------------
    // text
    // ------------------------------------------------------------------
    pub fn measure(&mut self, kind: FontKind, size: f32, s: &str) -> f32 {
        self.text.measure(kind, size, s)
    }

    /// Draw text with the top of its line box at `y`.
    pub fn text(&mut self, x: f32, y: f32, kind: FontKind, size: f32, color: C, s: &str) -> f32 {
        let clip = self.clip_arr();
        self.text.layout_line(s, kind, size, color, x, y, clip, &mut self.dl.text) - x
    }

    pub fn text_w(&mut self, x: f32, y: f32, kind: FontKind, size: f32, color: C, s: &str) -> f32 {
        let w = self.text.measure(kind, size, s);
        self.text(x, y, kind, size, color, s);
        w
    }

    pub fn text_right(&mut self, right: f32, y: f32, kind: FontKind, size: f32, color: C, s: &str) -> f32 {
        let w = self.text.measure(kind, size, s);
        self.text(right - w, y, kind, size, color, s);
        w
    }

    pub fn text_center(&mut self, cx: f32, y: f32, kind: FontKind, size: f32, color: C, s: &str) -> f32 {
        let w = self.text.measure(kind, size, s);
        self.text(cx - w * 0.5, y, kind, size, color, s);
        w
    }

    /// Draw text truncated with an ellipsis to fit in `max_w`.
    pub fn text_clip(&mut self, x: f32, y: f32, kind: FontKind, size: f32, color: C, s: &str, max_w: f32) -> f32 {
        if max_w <= 0.0 {
            return 0.0;
        }
        let full = self.text.measure(kind, size, s);
        let shown: String;
        let out = if full <= max_w {
            s
        } else {
            let ell = "…";
            let ell_w = self.text.measure(kind, size, ell);
            let mut acc = 0.0f32;
            let mut cut = String::new();
            for ch in s.chars() {
                let cw = self.text.measure(kind, size, &ch.to_string());
                if acc + cw + ell_w > max_w {
                    break;
                }
                acc += cw;
                cut.push(ch);
            }
            cut.push('…');
            shown = cut;
            &shown
        };
        let clip_rect = Rect::new(x - 1.0, y, max_w + 2.0, size * kind.line_h() + 2.0);
        self.push_clip(clip_rect);
        let w = self.text(x, y, kind, size, color, out);
        self.pop_clip();
        w.min(max_w)
    }

    /// Word/character wrapped text. Returns the height consumed.
    #[allow(clippy::too_many_arguments)]
    pub fn text_wrap(&mut self, x: f32, y: f32, kind: FontKind, size: f32, color: C, s: &str, max_w: f32, max_lines: usize) -> f32 {
        let line_h = size * kind.line_h();
        let mut cy = y;
        let mut lines = 0usize;
        for para in s.split('\n') {
            let mut line = String::new();
            let mut line_w = 0.0f32;
            let flush = |ui: &mut Self, line: &mut String, cy: &mut f32, lines: &mut usize| -> bool {
                if *lines >= max_lines {
                    return false;
                }
                ui.text(x, *cy, kind, size, color, line);
                *cy += line_h;
                *lines += 1;
                line.clear();
                true
            };
            for ch in para.chars() {
                let cw = self.text.measure(kind, size, &ch.to_string());
                if line_w + cw > max_w && !line.is_empty() {
                    if !flush(self, &mut line, &mut cy, &mut lines) {
                        return cy - y;
                    }
                    line_w = 0.0;
                }
                line.push(ch);
                line_w += cw;
            }
            if !line.is_empty() || para.is_empty() {
                if !flush(self, &mut line, &mut cy, &mut lines) {
                    return cy - y;
                }
            }
        }
        cy - y
    }

    // ------------------------------------------------------------------
    // widgets
    // ------------------------------------------------------------------
    pub fn button(&mut self, id: &str, r: Rect, label: &str, sub: &str, kind: BtnKind, enabled: bool) -> bool {
        let hovered = enabled && self.hovered(r);
        let hov = self.anim(&format!("hov:{id}"), if hovered { 1.0 } else { 0.0 });
        let press = self.anim(&format!("press:{id}"), if hovered && self.input.mouse_down { 1.0 } else { 0.0 });
        let clicked = hovered && self.input.clicked;
        let fx = self.pulse_key(&format!("click:{id}"), clicked, 0.30);
        let dim = if enabled { 1.0 } else { 0.32 };
        let radius = 7.0;
        // Subtle lift on hover, contract while pressed.
        let lift = hov * 0.9 - press * 1.1;
        let rr = r.inset(-lift, -lift);
        let seed = id_hash(id);
        let pulse = 0.5 + 0.5 * (self.time * 4.2 + seed * 6.0).sin();
        let acc = match kind {
            BtnKind::Primary => CYAN,
            BtnKind::Magenta => MAGENTA,
            BtnKind::Danger => RED,
            _ => CYAN,
        };
        if hov > 0.02 {
            self.glow_box(
                rr,
                alpha(acc, 0.5),
                14.0 + 6.0 * hov + 4.0 * press,
                (0.20 + 0.11 * pulse + 0.10 * press) * hov,
                radius,
            );
        }
        match kind {
            BtnKind::Primary => {
                let pd = 1.0 - 0.16 * press;
                let top = mix(rgb(46, 226, 248), rgb(130, 252, 255), hov * 0.7);
                let bot = mix(rgb(14, 146, 196), rgb(24, 198, 240), hov * 0.7);
                self.rect_grad_border(
                    rr,
                    alpha(top, dim * pd),
                    alpha(bot, dim * pd),
                    alpha(mix(CYAN_SOFT, WHITE, 0.35 * hov), (0.85 + 0.15 * pulse) * dim),
                    1.0,
                    radius,
                );
                // top highlight
                self.rect(Rect::new(rr.x + radius, rr.y + 1.0, rr.w - 2.0 * radius, 1.0), alpha(WHITE, (0.30 + 0.35 * hov) * (1.0 - 0.5 * press) * dim), 0.5);
                self.button_label(rr, label, sub, alpha(INK, dim * pd), alpha(rgb(8, 40, 56), 0.9 * dim));
            }
            BtnKind::Magenta => {
                let pd = 1.0 - 0.16 * press;
                let top = mix(rgb(255, 86, 220), rgb(255, 160, 240), hov * 0.7);
                let bot = mix(rgb(176, 24, 140), rgb(236, 56, 188), hov * 0.7);
                self.rect_grad_border(
                    rr,
                    alpha(top, dim * pd),
                    alpha(bot, dim * pd),
                    alpha(mix(PINK, WHITE, 0.3 * hov), (0.85 + 0.15 * pulse) * dim),
                    1.0,
                    radius,
                );
                self.rect(Rect::new(rr.x + radius, rr.y + 1.0, rr.w - 2.0 * radius, 1.0), alpha(WHITE, (0.28 + 0.32 * hov) * (1.0 - 0.5 * press) * dim), 0.5);
                self.button_label(rr, label, sub, alpha(INK, dim * pd), alpha(rgb(60, 4, 44), 0.9 * dim));
            }
            BtnKind::Ghost | BtnKind::Outline | BtnKind::Danger | BtnKind::Subtle => {
                let (acc, base_fill, base_border, base_text) = match kind {
                    BtnKind::Ghost | BtnKind::Outline => (CYAN, 0.09, 0.36, CYAN_SOFT),
                    BtnKind::Danger => (RED, 0.085, 0.4, rgb(255, 150, 168)),
                    _ => (CYAN, 0.05, 0.5, TEXT_DIM),
                };
                let fill = alpha(acc, (base_fill + 0.12 * hov + 0.07 * press) * dim);
                let border = alpha(acc, (base_border + 0.48 * hov + 0.12 * press) * dim);
                self.rect_border(rr, fill, border, 1.0, radius);
                // Left energy tick for outlined/ghost/danger buttons.
                if !matches!(kind, BtnKind::Subtle) && hov > 0.02 {
                    let hh = (rr.h - 14.0) * (0.4 + 0.6 * hov);
                    self.rect(Rect::new(rr.x + 1.0, rr.cy() - hh * 0.5, 2.0, hh), alpha(acc, 0.75 * hov), 1.0);
                }
                let text_col = if kind == BtnKind::Subtle {
                    mix(base_text, TEXT, hov)
                } else {
                    mix(base_text, WHITE, hov * 0.7 - press * 0.15)
                };
                self.button_label(rr, label, sub, alpha(text_col, dim * (1.0 - 0.08 * press)), alpha(acc, (0.6 + 0.3 * hov) * dim));
            }
        }
        // Hover sheen: a soft vertical highlight band sweeping across the button.
        if hov > 0.02 && enabled && !matches!(kind, BtnKind::Subtle) {
            let sweep = (self.time * 0.72 + seed).fract();
            let sx = rr.x - 26.0 + sweep * (rr.w + 52.0);
            self.push_clip(rr.inset(2.0, 2.0));
            self.glow_box(
                Rect::new(sx - 1.2, rr.y + 3.0, 2.4, rr.h - 6.0),
                alpha(mix(WHITE, acc, 0.25), 0.26 * hov),
                12.0,
                0.42 * hov,
                1.2,
            );
            self.pop_clip();
        }
        // Click ripple + soft flash at the pointer.
        if fx > 0.001 {
            let p = 1.0 - fx;
            let (mx, my) = self.input.press_pos;
            let cx = mx.clamp(rr.x + 8.0, rr.right() - 8.0);
            let cy = my.clamp(rr.y + 6.0, rr.bottom() - 6.0);
            let rad = 5.0 + rr.w.max(rr.h) * 0.42 * p;
            self.push_clip(rr.inset(0.5, 0.5));
            self.ring(cx, cy, rad, 1.8, alpha(mix(acc, WHITE, 0.35), 0.55 * fx));
            self.add_circle_glow(cx, cy, 12.0 + 18.0 * p, alpha(acc, 1.0), 0.20 * fx);
            self.pop_clip();
        }
        clicked
    }

    fn button_label(&mut self, r: Rect, label: &str, sub: &str, col: C, sub_col: C) {
        if sub.is_empty() {
            let size = 15.5;
            let th = size * FontKind::BodyBold.line_h();
            self.text_center(r.cx(), r.cy() - th * 0.5, FontKind::BodyBold, size, col, label);
        } else {
            let lh = 15.0 * FontKind::BodyBold.line_h();
            let sh = 10.0 * FontKind::Head.line_h();
            let total = lh + sh - 1.0;
            let y0 = r.cy() - total * 0.5;
            self.text_center(r.cx(), y0, FontKind::BodyBold, 15.0, col, label);
            self.text_center(r.cx(), y0 + lh - 1.0, FontKind::Head, 10.0, sub_col, sub);
        }
    }

    /// Small square-ish button showing a simple vector icon (e.g. "×", "＋").
    pub fn glyph_button(&mut self, id: &str, r: Rect, glyph: &str, kind: BtnKind, enabled: bool, size: f32) -> bool {
        let hovered = enabled && self.hovered(r);
        let hov = self.anim(&format!("hov:{id}"), if hovered { 1.0 } else { 0.0 });
        let press = self.anim(&format!("press:{id}"), if hovered && self.input.mouse_down { 1.0 } else { 0.0 });
        let clicked = hovered && self.input.clicked;
        let fx = self.pulse_key(&format!("click:{id}"), clicked, 0.26);
        let dim = if enabled { 1.0 } else { 0.35 };
        let acc = match kind {
            BtnKind::Primary => CYAN,
            BtnKind::Magenta => MAGENTA,
            BtnKind::Danger => RED,
            BtnKind::Subtle => TEXT_DIM,
            _ => CYAN,
        };
        let lift = hov * 0.6 - press * 0.9;
        let rr = r.inset(-lift, -lift);
        if hov > 0.02 && enabled {
            self.glow_box(rr, alpha(acc, 0.45), 9.0 + 4.0 * hov, (0.18 + 0.12 * hov) * hov, 5.0);
        }
        let border = alpha(acc, (0.35 + 0.5 * hov + 0.1 * press) * dim);
        let fill = alpha(acc, (0.08 + 0.16 * hov + 0.08 * press) * dim);
        self.rect_border(rr, fill, border, 1.0, 5.0);
        let th = size * FontKind::Body.line_h();
        let col = mix(if kind == BtnKind::Subtle { TEXT_DIM } else { acc }, WHITE, hov * 0.6);
        self.text_center(rr.cx(), rr.cy() - th * 0.5, FontKind::BodyBold, size, alpha(col, dim * (1.0 - 0.08 * press)), glyph);
        if fx > 0.001 {
            let p = 1.0 - fx;
            let cx = rr.cx();
            let cy = rr.cy();
            self.ring(cx, cy, 4.0 + rr.w.max(rr.h) * 0.5 * p, 1.5, alpha(mix(acc, WHITE, 0.3), 0.55 * fx));
            self.add_circle_glow(cx, cy, 8.0 + 12.0 * p, alpha(acc, 1.0), 0.18 * fx);
        }
        clicked
    }

    /// Title bar window control with hand-drawn vector icon. kind: 0 min, 1 max, 2 close.
    pub fn window_button(&mut self, id: &str, r: Rect, kind: u8) -> bool {
        let hovered = self.hovered(r);
        let hov = self.anim(&format!("hov:{id}"), if hovered { 1.0 } else { 0.0 });
        let press = self.anim(&format!("press:{id}"), if hovered && self.input.mouse_down { 1.0 } else { 0.0 });
        let clicked = hovered && self.input.clicked;
        let fx = self.pulse_key(&format!("click:{id}"), clicked, 0.26);
        let cx = r.cx();
        let cy = r.cy();
        let inner = r.inset(4.0, 3.0);
        let acc = if kind == 2 { RED } else { CYAN };
        if hov > 0.02 {
            let fill = if kind == 2 { 0.2 } else { 0.14 };
            self.rect(inner, alpha(acc, fill * hov + 0.08 * press * hov), 6.0);
            self.rect_border(inner, [0.0; 4], alpha(acc, (0.55 + 0.25 * hov) * hov), 1.0, 6.0);
            let pulse = 0.5 + 0.5 * (self.time * 4.0 + kind as f32).sin();
            self.glow_box(inner, alpha(acc, 0.42), 8.0 + 3.0 * hov, (0.22 + 0.10 * pulse) * hov, 6.0);
        }
        let col = if kind == 2 {
            mix(TEXT_DIM, WHITE, hov)
        } else {
            mix(TEXT_DIM, CYAN_SOFT, hov)
        };
        let yy = cy - press * 0.6;
        match kind {
            0 => self.line(cx - 6.0, yy, cx + 6.0, yy, 1.6, col),
            1 => self.rect_border(Rect::new(cx - 5.5, yy - 5.5, 11.0, 11.0), [0.0; 4], col, 1.5, 1.0),
            _ => {
                let d = 5.0;
                self.line_rot(cx, yy, d * 2.0, 1.7, 0.7853982, col);
                self.line_rot(cx, yy, d * 2.0, 1.7, -0.7853982, col);
            }
        }
        if fx > 0.001 {
            let p = 1.0 - fx;
            self.ring(cx, cy, 4.0 + 16.0 * p, 1.4, alpha(mix(acc, WHITE, 0.3), 0.5 * fx));
            self.add_circle_glow(cx, cy, 10.0 + 10.0 * p, alpha(acc, 1.0), 0.18 * fx);
        }
        clicked
    }

    pub fn checkbox(&mut self, id: &str, x: f32, y_center: f32, checked: &mut bool, label: &str) -> bool {
        let box_r = Rect::new(x, y_center - 9.5, 19.0, 19.0);
        let hit = Rect::new(x, y_center - 14.0, 19.0 + 9.0 + self.measure(FontKind::Body, 13.5, label), 28.0);
        let hovered = self.hovered(hit);
        let hov = self.anim(&format!("hov:{id}"), if hovered { 1.0 } else { 0.0 });
        let chk = self.anim(&format!("chk:{id}"), if *checked { 1.0 } else { 0.0 });
        let clicked = hovered && self.input.clicked;
        let fx = self.pulse_key(&format!("click:{id}"), clicked, 0.26);
        let acc = CYAN;
        let fill = alpha(acc, if *checked { 0.20 + 0.15 * hov } else { 0.04 + 0.1 * hov } * (0.45 + 0.55 * chk));
        let border = alpha(acc, (0.4 + 0.4 * hov) * (1.0 - chk) + 0.95 * chk);
        if chk > 0.02 || hov > 0.02 {
            self.glow_box(box_r, alpha(CYAN, 0.5), 10.0 + 3.0 * hov, (0.26 * hov + 0.12 * chk) * (1.0 + 0.2 * (self.time * 4.0).sin()), 4.0);
        }
        self.rect_border(box_r, fill, border, 1.2, 4.0);
        if chk > 0.02 {
            // Check mark draws in with the checked animation.
            let k = chk.clamp(0.0, 1.0);
            let p0 = (x + 4.4, y_center + 0.3);
            let p1 = (x + 8.3, y_center + 4.3);
            let p2 = (x + 14.8, y_center - 4.6);
            let m1 = (p0.0 + (p1.0 - p0.0) * (k * 2.0).min(1.0), p0.1 + (p1.1 - p0.1) * (k * 2.0).min(1.0));
            self.line(p0.0, p0.1, m1.0, m1.1, 1.9, alpha(CYAN_SOFT, k));
            if k > 0.5 {
                let k2 = (k - 0.5) * 2.0;
                self.line(p1.0, p1.1, p1.0 + (p2.0 - p1.0) * k2, p1.1 + (p2.1 - p1.1) * k2, 1.9, alpha(CYAN_SOFT, k));
            }
        }
        let th = 13.5 * FontKind::Body.line_h();
        let col = mix(TEXT_DIM, TEXT, hov);
        self.text(x + 27.0, y_center - th * 0.5, FontKind::Body, 13.5, col, label);
        if clicked {
            *checked = !*checked;
        }
        if fx > 0.001 {
            let p = 1.0 - fx;
            self.ring(box_r.cx(), box_r.cy(), 8.0 + 13.0 * p, 1.5, alpha(CYAN, 0.55 * fx));
        }
        clicked
    }

    pub fn segmented<T: Copy + PartialEq>(&mut self, id: &str, r: Rect, options: &[(T, &str)], value: &mut T) -> bool {
        let n = options.len().max(1) as f32;
        let gap = 3.0;
        let seg_w = (r.w - gap * (n - 1.0)) / n;
        let mut changed = false;
        for (i, (v, label)) in options.iter().enumerate() {
            let sr = Rect::new(r.x + i as f32 * (seg_w + gap), r.y, seg_w, r.h);
            let selected = *v == *value;
            let hovered = self.hovered(sr);
            let hov = self.anim(&format!("hov:{id}:{i}"), if hovered { 1.0 } else { 0.0 });
            let sel_k = self.anim(&format!("sel:{id}:{i}"), if selected { 1.0 } else { 0.0 });
            let press = self.anim(&format!("press:{id}:{i}"), if hovered && self.input.mouse_down { 1.0 } else { 0.0 });
            let clicked = hovered && self.input.clicked && !selected;
            let fx = self.pulse_key(&format!("click:{id}:{i}"), clicked, 0.26);
            let lift = hov * 0.5 - press * 0.7;
            let rr = sr.inset(-lift, -lift);
            if sel_k > 0.01 {
                let pulse = 0.5 + 0.5 * (self.time * 3.4 + i as f32 * 0.9).sin();
                self.rect_grad_border(rr, alpha(CYAN, 0.24 * sel_k), alpha(VIOLET, 0.16 * sel_k), alpha(CYAN, 0.9 * sel_k), 1.0, 5.0);
                self.glow_box(rr, alpha(CYAN, 0.4), 12.0, (0.18 + 0.06 * pulse) * sel_k, 5.0);
            }
            if sel_k < 0.99 {
                let f = 1.0 - sel_k;
                self.rect_border(rr, alpha(CYAN, (0.04 + 0.07 * hov) * f), alpha(CYAN, (0.22 + 0.3 * hov) * f), 1.0, 5.0);
            }
            let th = 13.5 * FontKind::Body.line_h();
            let col = mix(mix(TEXT_DIM, TEXT, hov), mix(CYAN_SOFT, WHITE, 0.35), sel_k);
            self.text_center(rr.cx(), rr.cy() - th * 0.5, FontKind::BodyBold, 13.5, col, label);
            if fx > 0.001 {
                let p = 1.0 - fx;
                self.push_clip(rr.inset(0.5, 0.5));
                self.ring(rr.cx(), rr.cy(), 4.0 + rr.w.max(rr.h) * 0.45 * p, 1.5, alpha(CYAN, 0.5 * fx));
                self.pop_clip();
            }
            if clicked {
                *value = *v;
                changed = true;
            }
        }
        changed
    }

    /// A compact "< value >" selector. Returns -1 / 0 / +1.
    pub fn stepper(&mut self, id: &str, r: Rect, text: &str, enabled: bool) -> i32 {
        let left = Rect::new(r.x, r.y, 32.0, r.h);
        let right = Rect::new(r.right() - 32.0, r.y, 32.0, r.h);
        let hov_l = enabled && self.hovered(left);
        let hov_r = enabled && self.hovered(right);
        let hov_l_a = self.anim(&format!("hov:{id}:l"), if hov_l { 1.0 } else { 0.0 });
        let hov_r_a = self.anim(&format!("hov:{id}:r"), if hov_r { 1.0 } else { 0.0 });
        let dim = if enabled { 1.0 } else { 0.4 };
        self.rect_border(r, alpha(INSET, 0.95), alpha(CYAN, 0.3 + 0.4 * hov_l_a.max(hov_r_a)), 1.0, 5.0);
        let th = 16.0 * FontKind::Body.line_h();
        self.text_center(left.cx(), left.cy() - th * 0.5 + 1.0, FontKind::BodyBold, 16.0, alpha(mix(TEXT_DIM, CYAN_SOFT, hov_l_a), dim), "‹");
        self.text_center(right.cx(), right.cy() - th * 0.5 + 1.0, FontKind::BodyBold, 16.0, alpha(mix(TEXT_DIM, CYAN_SOFT, hov_r_a), dim), "›");
        let cth = 13.5 * FontKind::Body.line_h();
        self.text_clip(r.x + 30.0, r.cy() - cth * 0.5, FontKind::Body, 13.5, alpha(TEXT, dim), text, r.w - 60.0);
        if hov_l && self.input.clicked {
            return -1;
        }
        if hov_r && self.input.clicked {
            return 1;
        }
        0
    }

    /// Text input widget. Returns true when the value changed.
    pub fn text_input(&mut self, id: &str, value: &mut String, r: Rect, opts: InputOpts) -> bool {
        let hovered = self.hovered(r);
        let focused = self.focus.as_deref() == Some(id);
        let key = format!("hov:{id}");
        let hov = self.anim(&key, if hovered { 1.0 } else { 0.0 });
        let mut changed = false;

        // ---- click and drag handling ----
        let size = 14.5;
        let kind = if opts.mono { FontKind::Mono } else { FontKind::Body };
        let pad_x = 10.0;
        let tx = r.x + pad_x;
        let avail = (r.w - pad_x * 2.0).max(1.0);
        let display_chars: Vec<char> = if opts.password {
            value.chars().map(|_| '•').collect()
        } else {
            value.chars().collect()
        };
        let char_len = display_chars.len();
        // Cumulative glyph widths, shared by hit testing and scrolling.
        let mut prefix = Vec::with_capacity(char_len + 1);
        prefix.push(0.0f32);
        for ch in &display_chars {
            let cw = self.measure(kind, size, &ch.to_string());
            prefix.push(prefix.last().copied().unwrap_or(0.0) + cw);
        }
        let total_w = prefix[char_len];
        let max_scroll = (total_w - avail).max(0.0);

        {
            let st = self.edits.entry(id.to_string()).or_default();
            if st.dragging && !focused {
                st.dragging = false;
            }
            // Extend a selection while the button stays down. Pointer positions
            // outside the text viewport clamp to the edge and auto-scroll.
            if focused && st.dragging {
                st.scroll = st.scroll.clamp(0.0, max_scroll);
                let px = self.input.mouse.0;
                let left = tx;
                let right = tx + avail;
                let step = (520.0 * self.dt).max(2.0);
                if px < left {
                    st.scroll = (st.scroll - step).max(0.0);
                } else if px > right {
                    st.scroll = (st.scroll + step).min(max_scroll);
                }
                let clamped_x = px.clamp(left, right);
                st.caret = hit_x(&prefix, tx - st.scroll, clamped_x).min(char_len);
                if st.sel.is_none() || st.sel == Some(st.caret) {
                    st.sel = st.sel.or(Some(st.caret));
                }
                if !self.input.mouse_down {
                    st.dragging = false;
                }
            }

            if hovered && self.input.clicked && self.input_enabled {
                let click_count = self.input.click_count.clamp(1, 3) as usize;
                let old_caret = st.caret.min(char_len);
                let base_scroll = if focused { st.scroll.clamp(0.0, max_scroll) } else { 0.0 };
                let mut caret = hit_x(&prefix, tx - base_scroll, self.input.press_pos.0).min(char_len);
                let mut anchor = caret;
                let mut dragging = false;
                match click_count {
                    1 => {
                        if self.input.shift && focused {
                            anchor = old_caret;
                        }
                        dragging = true;
                    }
                    2 if !opts.password => {
                        let (a, b) = word_bounds(&display_chars, caret);
                        anchor = a;
                        caret = b;
                    }
                    // Triple click — and any multi-click on a masked password —
                    // selects the whole value.
                    _ => {
                        anchor = 0;
                        caret = char_len;
                    }
                }
                if !focused {
                    *self.focus = Some(id.to_string());
                    self.focus_clicked = true;
                }
                st.caret = caret;
                st.sel = Some(anchor);
                st.dragging = dragging;
                st.blink = 0.0;
                st.scroll = base_scroll;
                self.focus_clicked = true;
            }
        }

        // ---- keyboard handling ----
        if focused && self.input_enabled {
            let st = self.edits.entry(id.to_string()).or_default();
            let chars_len = value.chars().count();
            st.caret = st.caret.min(chars_len);
            let mut caret = st.caret;
            let mut sel = st.sel.map(|s| s.min(chars_len));
            let mut blink_reset = false;

            // Normalise selection (anchor, caret).
            let sel_range = |caret: usize, sel: Option<usize>| -> Option<(usize, usize)> {
                sel.and_then(|a| if a != caret { Some((a.min(caret), a.max(caret))) } else { None })
            };

            for k in &self.input.keys {
                match k {
                    Key::Left => {
                        if caret > 0 {
                            caret -= 1;
                        }
                        sel = if self.input.shift { Some(sel.unwrap_or(st.caret)) } else { None };
                        blink_reset = true;
                    }
                    Key::Right => {
                        if caret < chars_len {
                            caret += 1;
                        }
                        sel = if self.input.shift { Some(sel.unwrap_or(st.caret)) } else { None };
                        blink_reset = true;
                    }
                    Key::Home => {
                        caret = 0;
                        sel = if self.input.shift { Some(sel.unwrap_or(st.caret)) } else { None };
                        blink_reset = true;
                    }
                    Key::End => {
                        caret = chars_len;
                        sel = if self.input.shift { Some(sel.unwrap_or(st.caret)) } else { None };
                        blink_reset = true;
                    }
                    Key::Backspace => {
                        if let Some((a, b)) = sel_range(caret, sel) {
                            let mut s: String = value.chars().take(a).collect();
                            s.extend(value.chars().skip(b));
                            *value = s;
                            caret = a;
                            sel = None;
                            changed = true;
                        } else if caret > 0 {
                            let mut s: String = value.chars().take(caret - 1).collect();
                            s.extend(value.chars().skip(caret));
                            *value = s;
                            caret -= 1;
                            changed = true;
                        }
                        blink_reset = true;
                    }
                    Key::Delete => {
                        if let Some((a, b)) = sel_range(caret, sel) {
                            let mut s: String = value.chars().take(a).collect();
                            s.extend(value.chars().skip(b));
                            *value = s;
                            caret = a;
                            sel = None;
                            changed = true;
                        } else if caret < chars_len {
                            let mut s: String = value.chars().take(caret).collect();
                            s.extend(value.chars().skip(caret + 1));
                            *value = s;
                            changed = true;
                        }
                        blink_reset = true;
                    }
                    Key::Enter => {
                        self.consumed_enter = true;
                    }
                    _ => {}
                }
            }

            // Text (keyboard + IME commit).
            let typed = self.input.text.clone();
            if !typed.is_empty() {
                if self.input.ctrl {
                    let lower = typed.to_ascii_lowercase();
                    if lower.contains('a') {
                        sel = Some(0);
                        caret = chars_len;
                    } else if lower.contains('v') {
                        if let Some(pasted) = crate::platform::clipboard_get() {
                            let clean: String = pasted.chars().filter(|c| *c != '\n' && *c != '\r').collect();
                            let (a, b) = sel_range(caret, sel).unwrap_or((caret, caret));
                            let mut s: String = value.chars().take(a).collect();
                            s.push_str(&clean);
                            s.extend(value.chars().skip(b));
                            *value = s;
                            caret = a + clean.chars().count();
                            sel = None;
                            changed = true;
                        }
                    } else if lower.contains('c') {
                        if let Some((a, b)) = sel_range(caret, sel) {
                            let s: String = value.chars().skip(a).take(b - a).collect();
                            crate::platform::clipboard_set(&s);
                        }
                    }
                } else {
                    let filtered: String = typed.chars().filter(|c| !c.is_control()).collect();
                    if !filtered.is_empty() {
                        let (a, b) = sel_range(caret, sel).unwrap_or((caret, caret));
                        let mut s: String = value.chars().take(a).collect();
                        s.push_str(&filtered);
                        s.extend(value.chars().skip(b));
                        *value = s;
                        caret = a + filtered.chars().count();
                        sel = None;
                        changed = true;
                    }
                }
                blink_reset = true;
            }
            st.caret = caret.min(value.chars().count());
            st.sel = sel;
            if changed || blink_reset {
                st.blink = 0.0;
            }
        }

        // ---- drawing ----
        let (border, fill) = if focused {
            (alpha(CYAN, 0.95), alpha(rgb(8, 22, 34), 0.96))
        } else if hovered {
            (alpha(CYAN, 0.5 + 0.2 * hov), alpha(INSET, 0.95))
        } else {
            (alpha(CYAN, 0.22), alpha(INSET, 0.9))
        };
        if focused {
            let pulse = 0.26 + 0.08 * (self.time * 3.0).sin();
            self.glow_box(r, alpha(CYAN, 0.5), 12.0, pulse, 5.0);
        }
        self.rect_border(r, fill, border, 1.0, 5.0);

        let display: String = if opts.password {
            value.chars().map(|_| '•').collect()
        } else {
            value.clone()
        };
        let chars: Vec<char> = display.chars().collect();
        let (caret, sel, scroll_old) = {
            let st = self.edits.entry(id.to_string()).or_default();
            (st.caret.min(chars.len()), st.sel.map(|s| s.min(chars.len())), st.scroll)
        };
        let preedit = if focused { self.input.preedit.clone() } else { None };

        // Glyph widths after any keyboard edit this frame.
        let mut widths = Vec::with_capacity(chars.len() + 1);
        widths.push(0.0f32);
        for ch in &chars {
            let cw = self.measure(kind, size, &ch.to_string());
            widths.push(widths.last().copied().unwrap_or(0.0) + cw);
        }
        let caret_px = widths[caret];
        let draw_max_scroll = (widths[chars.len()] - avail).max(0.0);
        let mut scroll = if focused { scroll_old } else { 0.0 };
        if focused {
            // Keep the caret visible.
            if caret_px - scroll > avail {
                scroll = caret_px - avail + 2.0;
            }
            if caret_px < scroll {
                scroll = (caret_px - 2.0).max(0.0);
            }
            scroll = scroll.clamp(0.0, draw_max_scroll);
        }
        self.edits.entry(id.to_string()).or_default().scroll = scroll;

        let inner_clip = Rect::new(r.x + 4.0, r.y + 2.0, r.w - 8.0, r.h - 4.0);
        self.push_clip(inner_clip);
        let line_h = size * kind.line_h();
        let ty = r.cy() - line_h * 0.5;

        // Selection highlight
        if focused {
            if let Some(anchor) = sel {
                if anchor != caret {
                    let (a, b) = if anchor < caret { (anchor, caret) } else { (caret, anchor) };
                    let xa = tx - scroll + widths[a];
                    let xb = tx - scroll + widths[b];
                    self.rect(Rect::new(xa, r.y + 6.0, (xb - xa).max(1.0), r.h - 12.0), alpha(CYAN, 0.22), 2.0);
                }
            }
        }

        // Text or placeholder
        if display.is_empty() && preedit.is_none() {
            self.text(tx, ty, FontKind::Body, size, alpha(TEXT_FAINT, 0.95), opts.placeholder);
        } else {
            self.text(tx - scroll, ty, kind, size, if focused { TEXT } else { rgb(228, 238, 250) }, &display);
        }

        // IME preedit
        let mut preedit_w = 0.0f32;
        if let Some(p) = &preedit {
            let px = tx - scroll + caret_px;
            preedit_w = self.text_w(px, ty, FontKind::Body, size, MAGENTA, p);
            self.line(px, r.y + r.h - 7.0, px + preedit_w, r.y + r.h - 7.0, 1.2, alpha(MAGENTA, 0.9));
        }

        // Caret
        if focused {
            let blink_on = if (self.time * 1.25).fract() < 0.56 { 1.0 } else { 0.0 };
            let cx = tx - scroll + caret_px + preedit_w;
            self.rect(Rect::new(cx, r.y + 7.0, 1.6, r.h - 14.0), alpha(if preedit.is_some() { MAGENTA } else { CYAN }, 0.25 + 0.75 * blink_on), 0.8);
        }
        self.pop_clip();

        changed
    }

    /// Map a (clamped) pointer position inside a multi-line text viewport to a
    /// visual line and character insertion index.
    #[allow(clippy::too_many_arguments)]
    fn text_area_hit(
        &mut self,
        chars: &[char],
        lines: &[(usize, usize)],
        kind: FontKind,
        size: f32,
        line_h: f32,
        tx: f32,
        top_y: f32,
        scroll_y: f32,
        px: f32,
        py: f32,
    ) -> (usize, usize) {
        let rel_y = (py - (top_y - scroll_y)).max(0.0);
        let li = ((rel_y / line_h).floor() as usize).min(lines.len() - 1);
        let (a, b) = lines[li];
        let mut col = 0usize;
        let mut acc = 0.0f32;
        for i in a..b {
            let cw = self.measure(kind, size, &chars[i].to_string());
            if px >= tx + acc + cw * 0.5 {
                col = i - a + 1;
            }
            acc += cw;
        }
        (li, (a + col).min(b))
    }

    /// Multi-line text editor (Enter inserts a newline, Up/Down move between
    /// lines, the view scrolls vertically to follow the caret). Returns true when
    /// the value changed.
    pub fn text_area(&mut self, id: &str, value: &mut String, r: Rect, opts: TextAreaOpts) -> bool {
        let hovered = self.hovered(r);
        let focused = self.focus.as_deref() == Some(id);
        let hov = self.anim(&format!("hov:{id}"), if hovered { 1.0 } else { 0.0 });
        let mut changed = false;
        let size = 13.5f32;
        let kind = if opts.mono { FontKind::Mono } else { FontKind::Body };
        let line_h = 20.0f32;
        let pad_x = 11.0f32;
        let pad_y = 7.0f32;
        let view_h = (r.h - pad_y * 2.0).max(line_h);

        let build_lines = |value: &str| -> (Vec<char>, Vec<(usize, usize)>) {
            let chars: Vec<char> = value.chars().collect();
            let mut lines = Vec::new();
            let mut start = 0usize;
            for (i, ch) in chars.iter().enumerate() {
                if *ch == '\n' {
                    lines.push((start, i));
                    start = i + 1;
                }
            }
            lines.push((start, chars.len()));
            (chars, lines)
        };

        // ---- click and drag handling ----
        {
            let (chars, lines) = build_lines(value);
            let tx = r.x + pad_x;
            let top_y = r.y + pad_y;
            let max_scroll = ((lines.len() as f32 * line_h) - view_h).max(0.0);
            let st_snap = self.edits.get(id).cloned().unwrap_or_default();
            let st = self.edits.entry(id.to_string()).or_default();
            let was_dragging = st.dragging && focused;
            if st.dragging && !focused {
                st.dragging = false;
            }
            let mut drag_scroll = st.scroll_y.clamp(0.0, max_scroll);
            let mut drag_sel = st.sel;

            // Extend the selection across lines while the button is held. The
            // view scrolls when the pointer leaves the visible text band.
            if was_dragging {
                let (px, py) = self.input.mouse;
                let step = (420.0 * self.dt).max(2.0);
                if py < top_y {
                    drag_scroll = (drag_scroll - step).max(0.0);
                } else if py > top_y + view_h {
                    drag_scroll = (drag_scroll + step).min(max_scroll);
                }
                let clamped_y = py.clamp(top_y, top_y + view_h - 0.5);
                let (_li, caret) = self.text_area_hit(
                    &chars, &lines, kind, size, line_h, tx, top_y, drag_scroll, px, clamped_y,
                );
                let caret = caret.min(chars.len());
                if drag_sel.is_none() {
                    drag_sel = Some(caret);
                }
                let st = self.edits.entry(id.to_string()).or_default();
                st.caret = caret;
                st.sel = drag_sel;
                st.scroll_y = drag_scroll;
                if !self.input.mouse_down {
                    st.dragging = false;
                }
            }

            if hovered && self.input.clicked && self.input_enabled {
                let click_count = self.input.click_count.clamp(1, 3) as usize;
                let old_caret = st_snap.caret.min(chars.len());
                let base_scroll = if focused { st_snap.scroll_y.clamp(0.0, max_scroll) } else { 0.0 };
                let (px, py) = self.input.press_pos;
                let (li, mut caret) = self.text_area_hit(
                    &chars, &lines, kind, size, line_h, tx, top_y, base_scroll, px, py,
                );
                let (line_a, line_b) = lines[li];
                let mut anchor = caret;
                let mut dragging = false;
                match click_count {
                    1 => {
                        if self.input.shift && focused {
                            anchor = old_caret;
                        }
                        dragging = true;
                    }
                    2 => {
                        let local = caret.clamp(line_a, line_b) - line_a;
                        let (wa, wb) = word_bounds(&chars[line_a..line_b], local);
                        anchor = line_a + wa;
                        caret = line_a + wb;
                    }
                    // Triple click selects the paragraph under the pointer.
                    _ => {
                        anchor = line_a;
                        caret = line_b;
                    }
                }
                if !focused {
                    *self.focus = Some(id.to_string());
                }
                let st = self.edits.entry(id.to_string()).or_default();
                st.caret = caret.min(chars.len());
                st.sel = Some(anchor.min(chars.len()));
                st.dragging = dragging;
                st.scroll_y = base_scroll;
                st.blink = 0.0;
                self.focus_clicked = true;
            }
        }

        // ---- keyboard handling ----
        if focused && self.input_enabled {
            let (chars, lines) = build_lines(value);
            let total = chars.len();
            let st = self.edits.entry(id.to_string()).or_default();
            let mut caret = st.caret.min(total);
            let mut sel = st.sel.map(|s| s.min(total));
            let mut blink_reset = false;
            let sel_range = |caret: usize, sel: Option<usize>| -> Option<(usize, usize)> {
                sel.and_then(|a| if a != caret { Some((a.min(caret), a.max(caret))) } else { None })
            };
            let delete_range = |value: &mut String, a: usize, b: usize| {
                let ba = byte_of_char(value, a);
                let bb = byte_of_char(value, b);
                value.replace_range(ba..bb, "");
            };
            let mut cur_line = 0usize;
            for (i, (a, b)) in lines.iter().enumerate() {
                if caret >= *a && caret <= *b {
                    cur_line = i;
                    break;
                }
                cur_line = i;
            }
            for k in &self.input.keys {
                match k {
                    Key::Left => {
                        if let Some((a, _)) = sel_range(caret, sel) {
                            caret = a;
                        } else if caret > 0 {
                            caret -= 1;
                        }
                        sel = None;
                        blink_reset = true;
                    }
                    Key::Right => {
                        if let Some((_, b)) = sel_range(caret, sel) {
                            caret = b;
                        } else if caret < total {
                            caret += 1;
                        }
                        sel = None;
                        blink_reset = true;
                    }
                    Key::Up => {
                        if cur_line > 0 {
                            let col = caret.saturating_sub(lines[cur_line].0);
                            let (a, b) = lines[cur_line - 1];
                            caret = (a + col).min(b);
                            cur_line -= 1;
                        }
                        sel = None;
                        blink_reset = true;
                    }
                    Key::Down => {
                        if cur_line + 1 < lines.len() {
                            let col = caret.saturating_sub(lines[cur_line].0);
                            let (a, b) = lines[cur_line + 1];
                            caret = (a + col).min(b);
                            cur_line += 1;
                        }
                        sel = None;
                        blink_reset = true;
                    }
                    Key::Home => {
                        caret = lines[cur_line].0;
                        sel = None;
                        blink_reset = true;
                    }
                    Key::End => {
                        caret = lines[cur_line].1;
                        sel = None;
                        blink_reset = true;
                    }
                    Key::Enter => {
                        let (a, b) = sel_range(caret, sel).unwrap_or((caret, caret));
                        let ba = byte_of_char(value, a);
                        let bb = byte_of_char(value, b);
                        value.replace_range(ba..bb, "\n");
                        caret = a + 1;
                        sel = None;
                        changed = true;
                        blink_reset = true;
                    }
                    Key::Backspace => {
                        if let Some((a, b)) = sel_range(caret, sel) {
                            delete_range(value, a, b);
                            caret = a;
                            sel = None;
                            changed = true;
                        } else if caret > 0 {
                            delete_range(value, caret - 1, caret);
                            caret -= 1;
                            changed = true;
                        }
                        blink_reset = true;
                    }
                    Key::Delete => {
                        if let Some((a, b)) = sel_range(caret, sel) {
                            delete_range(value, a, b);
                            caret = a;
                            sel = None;
                            changed = true;
                        } else if caret < total {
                            delete_range(value, caret, caret + 1);
                            changed = true;
                        }
                        blink_reset = true;
                    }
                    _ => {}
                }
                if changed {
                    break; // positions from the snapshot are stale after an edit
                }
            }
            if !changed {
                let typed = self.input.text.clone();
                if !typed.is_empty() {
                    if self.input.ctrl {
                        let lower = typed.to_ascii_lowercase();
                        if lower.contains('a') {
                            sel = Some(0);
                            caret = total;
                        } else if lower.contains('v') {
                            if let Some(pasted) = crate::platform::clipboard_get() {
                                let clean: String = pasted
                                    .replace("\r\n", "\n")
                                    .replace('\r', "\n")
                                    .chars()
                                    .filter(|c| *c != '\0')
                                    .collect();
                                let (a, b) = sel_range(caret, sel).unwrap_or((caret, caret));
                                let ba = byte_of_char(value, a);
                                let bb = byte_of_char(value, b);
                                value.replace_range(ba..bb, &clean);
                                caret = a + clean.chars().count();
                                sel = None;
                                changed = true;
                            }
                        } else if lower.contains('c') {
                            if let Some((a, b)) = sel_range(caret, sel) {
                                let s: String = chars[a..b.min(chars.len())].iter().collect();
                                crate::platform::clipboard_set(&s);
                            }
                        }
                    } else {
                        let filtered: String = typed
                            .chars()
                            .filter(|c| *c == '\n' || !c.is_control())
                            .collect();
                        if !filtered.is_empty() {
                            let (a, b) = sel_range(caret, sel).unwrap_or((caret, caret));
                            let ba = byte_of_char(value, a);
                            let bb = byte_of_char(value, b);
                            value.replace_range(ba..bb, &filtered);
                            caret = a + filtered.chars().count();
                            sel = None;
                            changed = true;
                        }
                    }
                    blink_reset = true;
                }
            }
            let st = self.edits.entry(id.to_string()).or_default();
            st.caret = caret.min(value.chars().count());
            st.sel = sel;
            if changed || blink_reset {
                st.blink = 0.0;
            }
        }

        // ---- drawing ----
        let (chars, lines) = build_lines(value);
        let total = chars.len();
        let (border, fill) = if focused {
            (alpha(CYAN, 0.95), alpha(rgb(8, 22, 34), 0.96))
        } else if hovered {
            (alpha(CYAN, 0.5 + 0.2 * hov), alpha(INSET, 0.95))
        } else {
            (alpha(CYAN, 0.22), alpha(INSET, 0.9))
        };
        if focused {
            let pulse = 0.26 + 0.08 * (self.time * 3.0).sin();
            self.glow_box(r, alpha(CYAN, 0.5), 12.0, pulse, 5.0);
        }
        self.rect_border(r, fill, border, 1.0, 6.0);
        let (caret, sel, mut scroll_y) = {
            let st = self.edits.entry(id.to_string()).or_default();
            let c = st.caret.min(total);
            (c, st.sel.map(|s| s.min(total)), if focused { st.scroll_y } else { 0.0 })
        };
        let mut cline = 0usize;
        for (i, (a, b)) in lines.iter().enumerate() {
            if caret >= *a && caret <= *b {
                cline = i;
                break;
            }
            cline = i;
        }
        let max_scroll = ((lines.len() as f32 * line_h) - view_h).max(0.0);
        if focused {
            let cy = cline as f32 * line_h;
            if cy - scroll_y > view_h - line_h {
                scroll_y = cy - (view_h - line_h);
            }
            if cy < scroll_y {
                scroll_y = cy;
            }
            scroll_y = scroll_y.clamp(0.0, max_scroll);
            self.edits.entry(id.to_string()).or_default().scroll_y = scroll_y;
        }
        let inner_clip = Rect::new(r.x + 4.0, r.y + 3.0, r.w - 8.0, r.h - 6.0);
        self.push_clip(inner_clip);
        let tx = r.x + pad_x;
        let top_y = r.y + pad_y;
        let preedit = if focused { self.input.preedit.clone() } else { None };
        if value.is_empty() && preedit.is_none() {
            let mut py = top_y;
            for pl in opts.placeholder.split('\n') {
                self.text(tx, py - scroll_y, FontKind::Body, 13.0, alpha(TEXT_FAINT, 0.9), pl);
                py += line_h;
            }
        } else {
            let first = (scroll_y / line_h).floor().max(0.0) as usize;
            let visible = (view_h / line_h).ceil() as usize + 2;
            let last = (first + visible).min(lines.len());
            // Selection highlight (per line spans).
            if focused {
                if let Some(anchor) = sel {
                    if anchor != caret {
                        let (sa, sb) = if anchor < caret { (anchor, caret) } else { (caret, anchor) };
                        for li in first..last {
                            let (a, b) = lines[li];
                            if sb <= a || sa > b {
                                continue;
                            }
                            let la = sa.max(a).min(b);
                            let lb = sb.max(a).min(b);
                            let s1: String = chars[a..la].iter().collect();
                            let s2: String = chars[a..lb].iter().collect();
                            let xa = tx + self.measure(kind, size, &s1);
                            let xb = tx + self.measure(kind, size, &s2);
                            let spans_newline = sb > b && sa <= b;
                            let w = (xb - xa).max(if spans_newline { 5.0 } else { 0.0 });
                            if w > 0.0 {
                                self.rect(
                                    Rect::new(xa, top_y + li as f32 * line_h - scroll_y, w, line_h - 2.0),
                                    alpha(CYAN, 0.2),
                                    2.0,
                                );
                            }
                        }
                    }
                }
            }
            for li in first..last {
                let (a, b) = lines[li];
                let s: String = chars[a..b].iter().collect();
                let y = top_y + li as f32 * line_h - scroll_y;
                self.text(tx, y, kind, size, if focused { TEXT } else { rgb(228, 238, 250) }, &s);
            }
            let mut preedit_w = 0.0f32;
            let line_start = lines[cline].0;
            let prefix: String = chars[line_start..caret].iter().collect();
            let px = tx + self.measure(kind, size, &prefix);
            let py = top_y + cline as f32 * line_h - scroll_y;
            if let Some(p) = &preedit {
                preedit_w = self.text_w(px, py, FontKind::Body, size, MAGENTA, p);
                self.line(px, py + 17.0, px + preedit_w, py + 17.0, 1.2, alpha(MAGENTA, 0.9));
            }
            if focused {
                let blink_on = if (self.time * 1.25).fract() < 0.56 { 1.0 } else { 0.0 };
                self.rect(
                    Rect::new(px + preedit_w, py + 1.0, 1.6, 17.0),
                    alpha(if preedit.is_some() { MAGENTA } else { CYAN }, 0.25 + 0.75 * blink_on),
                    0.8,
                );
            }
        }
        self.pop_clip();
        // Thin vertical scroll indicator when the content exceeds the box.
        if lines.len() as f32 * line_h > view_h + 0.5 {
            let track_h = r.h - 10.0;
            let thumb_h = (track_h * view_h / (lines.len() as f32 * line_h)).max(18.0);
            let ty = r.y + 5.0 + (track_h - thumb_h) * (scroll_y / max_scroll.max(0.001));
            self.rect(Rect::new(r.right() - 6.0, r.y + 5.0, 3.0, track_h), alpha(CYAN, 0.1), 1.5);
            self.rect(Rect::new(r.right() - 6.0, ty, 3.0, thumb_h), alpha(CYAN, 0.5), 1.5);
        }
        changed
    }

    /// Handle mouse wheel + thumb dragging for a scroll area. Call before drawing content.
    pub fn scroll_begin(&mut self, id: &str, r: Rect, content_h: f32, offset: &mut f32) {
        let max_off = (content_h - r.h).max(0.0);
        if self.input_enabled && r.contains(self.input.mouse.0, self.input.mouse.1) && self.clips.last().map_or(true, |c| c.contains(self.input.mouse.0, self.input.mouse.1)) {
            let parent_has = self.clips.len() <= 1;
            if parent_has && self.input.wheel.abs() > 0.0 {
                *offset -= self.input.wheel * 52.0;
            }
        }
        *offset = offset.clamp(0.0, max_off);
        if content_h <= r.h + 0.5 || max_off <= 0.0 {
            return;
        }
        let track = Rect::new(r.right() - 7.0, r.y + 4.0, 4.0, r.h - 8.0);
        let thumb_h = (track.h * r.h / content_h).clamp(26.0, track.h);
        let mut thumb_y = track.y + (track.h - thumb_h) * (*offset / max_off);
        let hit = Rect::new(track.x - 5.0, track.y, 14.0, track.h);
        let track_hover = self.hovered(hit);
        let dragging_me = self.scroll_drag.as_ref().map_or(false, |d| d.id == id);
        if self.input_enabled {
            if dragging_me {
                if self.input.mouse_down {
                    if let Some(d) = self.scroll_drag.as_ref() {
                        let ny = (self.input.mouse.1 - d.grab - track.y).clamp(0.0, track.h - thumb_h);
                        *offset = ny / (track.h - thumb_h).max(1.0) * max_off;
                        thumb_y = track.y + ny;
                    }
                } else {
                    *self.scroll_drag = None;
                }
            } else if self.input.clicked && track_hover {
                if self.input.mouse.1 >= thumb_y && self.input.mouse.1 <= thumb_y + thumb_h {
                    *self.scroll_drag = Some(ScrollDrag {
                        id: id.to_string(),
                        grab: self.input.mouse.1 - thumb_y,
                    });
                } else {
                    let ny = (self.input.mouse.1 - track.y - thumb_h * 0.5).clamp(0.0, track.h - thumb_h);
                    *offset = ny / (track.h - thumb_h).max(1.0) * max_off;
                    thumb_y = track.y + ny;
                }
            }
        }
        self.push_clip(Rect::new(r.x, r.y, r.w, r.h));
        let active = track_hover || dragging_me;
        self.rect(Rect::new(track.x, track.y, track.w, track.h), alpha(CYAN, 0.1), 2.0);
        self.rect(Rect::new(track.x, thumb_y, track.w, thumb_h), alpha(CYAN, if active { 0.9 } else { 0.45 }), 2.0);
        self.pop_clip();
    }

    pub fn sparkline(&mut self, r: Rect, values: &[f32], max_value: f32, color: C) {
        self.rect_border(r, alpha(INSET, 0.7), alpha(color, 0.22), 1.0, 6.0);
        for i in 1..4 {
            let y = r.y + r.h * i as f32 / 4.0;
            self.rect(Rect::new(r.x + 6.0, y, r.w - 12.0, 1.0), alpha(LINE, 0.35), 0.5);
        }
        if values.len() < 2 {
            return;
        }
        let max = max_value.max(1.0);
        let n = values.len();
        let dx = (r.w - 12.0) / (n - 1) as f32;
        let pts: Vec<(f32, f32)> = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let x = r.x + 6.0 + i as f32 * dx;
                let y = r.bottom() - 6.0 - (v.clamp(0.0, max) / max) * (r.h - 12.0);
                (x, y)
            })
            .collect();
        // Soft glow under the curve.
        for i in 0..n - 1 {
            let (x1, y1) = pts[i];
            let (_x2, y2) = pts[i + 1];
            self.rect(Rect::new(x1, (y1 + y2) * 0.5, dx + 1.0, (r.bottom() - 4.0) - (y1 + y2) * 0.5), alpha(color, 0.07), 0.0);
        }
        for i in 0..n - 1 {
            let (x1, y1) = pts[i];
            let (x2, y2) = pts[i + 1];
            self.line(x1, y1, x2, y2, 3.0, alpha(color, 0.18));
            self.line(x1, y1, x2, y2, 1.4, alpha(color, 0.95));
        }
        let (lx, ly) = pts[n - 1];
        self.add_circle_glow(lx, ly, 12.0, color, 0.5);
        self.circle(lx, ly, 2.4, mix(color, WHITE, 0.5));
    }

    /// Standard panel background with corner brackets. Returns the inner rect (padded).
    pub fn panel(&mut self, r: Rect, accent: C) -> Rect {
        self.rect(r, PANEL, 10.0);
        self.rect_border(r, [0.0; 4], alpha(LINE, 0.75), 1.0, 10.0);
        // corner brackets
        let c = 12.0;
        let t = 1.6;
        let col = alpha(accent, 0.85);
        // top-left
        self.rect(Rect::new(r.x + 1.0, r.y + 1.0, c, t), col, 0.8);
        self.rect(Rect::new(r.x + 1.0, r.y + 1.0, t, c), col, 0.8);
        // bottom-right
        self.rect(Rect::new(r.right() - 1.0 - c, r.bottom() - 1.0 - t, c, t), col, 0.8);
        self.rect(Rect::new(r.right() - 1.0 - t, r.bottom() - 1.0 - c, t, c), col, 0.8);
        r
    }

    /// Section header line: small accent bar + title + optional right tag.
    pub fn section_title(&mut self, x: f32, y: f32, accent: C, title: &str, tag: &str) {
        self.rect(Rect::new(x, y + 2.0, 3.0, 16.0), accent, 1.5);
        self.glow_box(Rect::new(x, y + 2.0, 3.0, 16.0), alpha(accent, 0.6), 8.0, 0.35, 1.5);
        let size = 15.0;
        self.text(x + 11.0, y - 1.0, FontKind::BodyBold, size, TEXT, title);
        if !tag.is_empty() {
            let tw = self.measure(FontKind::BodyBold, size, title);
            self.text(x + 11.0 + tw + 10.0, y + 2.0, FontKind::Head, 11.5, alpha(accent, 0.9), tag);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(s: &str, pos: usize) -> (usize, usize) {
        let chars: Vec<char> = s.chars().collect();
        word_bounds(&chars, pos)
    }

    #[test]
    fn word_bounds_selects_identifier() {
        assert_eq!(bounds("--name my_app.exe", 8), (7, 13));
        assert_eq!(bounds("--name my_app.exe", 13), (13, 14));
    }

    #[test]
    fn word_bounds_handles_edges_and_unicode() {
        assert_eq!(bounds("", 0), (0, 0));
        assert_eq!(bounds("abc", 0), (0, 3));
        assert_eq!(bounds("abc", 3), (0, 3));
        assert_eq!(bounds("服务名称 abc", 2), (0, 4));
    }

    #[test]
    fn hit_x_uses_glyph_midpoints() {
        let prefix = [0.0, 10.0, 20.0];
        assert_eq!(hit_x(&prefix, 100.0, 90.0), 0);
        assert_eq!(hit_x(&prefix, 100.0, 106.0), 1);
        assert_eq!(hit_x(&prefix, 100.0, 116.0), 2);
        assert_eq!(hit_x(&prefix, 100.0, 400.0), 2);
    }
}
