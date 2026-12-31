//! Immediate-mode UI core: draw list, input, text helpers and reusable widgets.

use std::collections::HashMap;

use crate::fonts::{FontKind, TextSystem};
use crate::gfx::{
    DrawList, SdfInst, SDF_FLAG_ARC, SDF_FLAG_GLOW_BOX, SDF_FLAG_GLOW_RADIAL,
    SDF_FLAG_GRAD_H, SDF_FLAG_GRAD_V, SDF_FLAG_ROT_BOX,
};
use crate::theme::*;

mod input;
mod widgets;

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

/// Rebuild the character buffer and visual line ranges for a multi-line editor.
fn build_lines_into(value: &str, chars: &mut Vec<char>, lines: &mut Vec<(usize, usize)>) {
    chars.clear();
    chars.extend(value.chars());
    lines.clear();
    let mut start = 0usize;
    for (i, ch) in chars.iter().enumerate() {
        if *ch == '\n' {
            lines.push((start, i));
            start = i + 1;
        }
    }
    lines.push((start, chars.len()));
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

const FNV64_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV64_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv64_bytes(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(FNV64_PRIME);
    }
    h
}

/// Stable, allocation-free animation key for a widget id plus a tag
/// (`"hov"`, `"press"`, `"click"`, ...). 0xFF never appears in UTF-8, so the
/// tag/id boundary is unambiguous.
pub fn anim_key(tag: &str, id: &str) -> u64 {
    let h = fnv64_bytes(FNV64_OFFSET, tag.as_bytes());
    let h = fnv64_bytes(h ^ 0xFF, id.as_bytes());
    h
}

/// Like `anim_key`, with an index suffix (segmented options, tabs, ...).
pub fn anim_key_idx(tag: &str, id: &str, idx: usize) -> u64 {
    let h = fnv64_bytes(FNV64_OFFSET, tag.as_bytes());
    let h = fnv64_bytes(h ^ 0xFF, id.as_bytes());
    let h = fnv64_bytes(h ^ 0xFF, &(idx as u64).to_le_bytes());
    h
}

/// Numeric-only animation key (row/card indices without a string id).
pub fn anim_key_num(tag: &str, idx: usize) -> u64 {
    let h = fnv64_bytes(FNV64_OFFSET, tag.as_bytes());
    fnv64_bytes(h ^ 0xFF, &(idx as u64).to_le_bytes())
}

/// Reusable per-frame scratch buffers owned by the app and lent to `Ui`,
/// so widget internals stop allocating short-lived Vecs/Strings every frame.
#[derive(Default)]
pub struct UiScratch {
    pub clips: Vec<Rect>,
    pub chars: Vec<char>,
    pub lines: Vec<(usize, usize)>,
    pub widths: Vec<f32>,
    pub pts: Vec<(f32, f32)>,
    pub buf: String,
}

pub struct Ui<'a> {
    pub dl: &'a mut DrawList,
    pub text: &'a mut TextSystem,
    pub input: &'a RawInput,
    pub vp: (f32, f32),
    pub dt: f32,
    pub time: f32,
    pub scratch: &'a mut UiScratch,
    pub focus: &'a mut Option<String>,
    pub anims: &'a mut HashMap<u64, f32>,
    pub edits: &'a mut HashMap<String, EditState>,
    pub scroll_drag: &'a mut Option<ScrollDrag>,
    pub input_enabled: bool,
    pub focus_clicked: bool,
}

impl<'a> Ui<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        text: &'a mut TextSystem,
        dl: &'a mut DrawList,
        input: &'a RawInput,
        vp: (f32, f32),
        dt: f32,
        time: f32,
        focus: &'a mut Option<String>,
        anims: &'a mut HashMap<u64, f32>,
        edits: &'a mut HashMap<String, EditState>,
        scroll_drag: &'a mut Option<ScrollDrag>,
        scratch: &'a mut UiScratch,
    ) -> Self {
        Self {
            dl,
            text,
            input,
            vp,
            dt,
            time,
            scratch,
            focus,
            anims,
            edits,
            scroll_drag,
            input_enabled: true,
            focus_clicked: false,
        }
    }

    // ------------------------------------------------------------------
    // clipping
    // ------------------------------------------------------------------
    pub fn clip(&self) -> Rect {
        self.scratch
            .clips
            .last()
            .copied()
            .unwrap_or(Rect::new(0.0, 0.0, self.vp.0, self.vp.1))
    }
    pub fn push_clip(&mut self, r: Rect) {
        let c = self.clip().intersect(&r);
        self.scratch.clips.push(c);
    }
    pub fn pop_clip(&mut self) {
        self.scratch.clips.pop();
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

    pub fn anim(&mut self, key: u64, target: f32) -> f32 {
        let speed = 16.0;
        let v = self.anims.entry(key).or_insert(target);
        let k = 1.0 - (-self.dt * speed).exp();
        *v += (target - *v) * k;
        if (*v - target).abs() < 0.002 {
            *v = target;
        }
        *v
    }

    /// One-shot interaction pulse: returns remaining strength (1 -> 0) and
    /// resets to 1 when `trigger` is true. Ticked down by dt every call.
    pub fn pulse_key(&mut self, key: u64, trigger: bool, dur: f32) -> f32 {
        let dt = self.dt;
        let v = self.anims.entry(key).or_insert(0.0);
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

    pub fn measure_char(&mut self, kind: FontKind, size: f32, ch: char) -> f32 {
        self.text.measure_char(kind, size, ch)
    }

    pub fn measure_chars(&mut self, kind: FontKind, size: f32, chars: &[char]) -> f32 {
        self.text.measure_chars(kind, size, chars)
    }

    /// Draw text with the top of its line box at `y`.
    pub fn text(&mut self, x: f32, y: f32, kind: FontKind, size: f32, color: C, s: &str) -> f32 {
        let clip = self.clip_arr();
        self.text.layout_line(s, kind, size, color, x, y, clip, &mut self.dl.text) - x
    }

    /// Draw a run of characters already split out of a string.
    pub fn text_chars(&mut self, x: f32, y: f32, kind: FontKind, size: f32, color: C, chars: &[char]) -> f32 {
        let clip = self.clip_arr();
        self.text.layout_chars(chars, kind, size, color, x, y, clip, &mut self.dl.text) - x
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
        let mut buf = std::mem::take(&mut self.scratch.buf);
        buf.clear();
        let out: &str = if full <= max_w {
            s
        } else {
            let ell = "…";
            let ell_w = self.text.measure(kind, size, ell);
            let mut acc = 0.0f32;
            for ch in s.chars() {
                let cw = self.text.measure_char(kind, size, ch);
                if acc + cw + ell_w > max_w {
                    break;
                }
                acc += cw;
                buf.push(ch);
            }
            buf.push('…');
            &buf
        };
        let clip_rect = Rect::new(x - 1.0, y, max_w + 2.0, size * kind.line_h() + 2.0);
        self.push_clip(clip_rect);
        let w = self.text(x, y, kind, size, color, out);
        self.pop_clip();
        self.scratch.buf = buf;
        w.min(max_w)
    }

    /// Word/character wrapped text. Returns the height consumed.
    #[allow(clippy::too_many_arguments)]
    pub fn text_wrap(&mut self, x: f32, y: f32, kind: FontKind, size: f32, color: C, s: &str, max_w: f32, max_lines: usize) -> f32 {
        let line_h = size * kind.line_h();
        let mut cy = y;
        let mut lines = 0usize;
        let mut line = std::mem::take(&mut self.scratch.buf);
        for para in s.split('\n') {
            line.clear();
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
                let cw = self.text.measure_char(kind, size, ch);
                if line_w + cw > max_w && !line.is_empty() {
                    if !flush(self, &mut line, &mut cy, &mut lines) {
                        self.scratch.buf = line;
                        return cy - y;
                    }
                    line_w = 0.0;
                }
                line.push(ch);
                line_w += cw;
            }
            if !line.is_empty() || para.is_empty() {
                if !flush(self, &mut line, &mut cy, &mut lines) {
                    self.scratch.buf = line;
                    return cy - y;
                }
            }
        }
        self.scratch.buf = line;
        cy - y
    }


    /// Handle mouse wheel + thumb dragging for a scroll area. Call before drawing content.
    pub fn scroll_begin(&mut self, id: &str, r: Rect, content_h: f32, offset: &mut f32) {
        let max_off = (content_h - r.h).max(0.0);
        if self.input_enabled && r.contains(self.input.mouse.0, self.input.mouse.1) && self.scratch.clips.last().map_or(true, |c| c.contains(self.input.mouse.0, self.input.mouse.1)) {
            let parent_has = self.scratch.clips.len() <= 1;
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
        let mut pts = std::mem::take(&mut self.scratch.pts);
        pts.clear();
        for (i, v) in values.iter().enumerate() {
            let x = r.x + 6.0 + i as f32 * dx;
            let y = r.bottom() - 6.0 - (v.clamp(0.0, max) / max) * (r.h - 12.0);
            pts.push((x, y));
        }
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
        self.scratch.pts = pts;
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

    #[test]
    fn anim_keys_are_stable_and_distinct() {
        // Stable across calls (in-memory HashMap<u64, f32> keys survive frames).
        assert_eq!(anim_key("hov", "btn:run"), anim_key("hov", "btn:run"));
        assert_eq!(anim_key_idx("tab", "tabs", 2), anim_key_idx("tab", "tabs", 2));
        assert_eq!(anim_key_num("stat", 3), anim_key_num("stat", 3));
        // Different tags / ids / indices never alias.
        assert_ne!(anim_key("hov", "x"), anim_key("press", "x"));
        assert_ne!(anim_key("hov", "x"), anim_key("hov", "y"));
        assert_ne!(anim_key_idx("tab", "tabs", 0), anim_key_idx("tab", "tabs", 1));
        assert_ne!(anim_key_idx("tab", "tabs", 1), anim_key_idx("tab", "tabs:1", 0));
        assert_ne!(anim_key_num("stat", 0), anim_key_num("stat", 1));
        assert_ne!(anim_key_num("stat", 0), anim_key_idx("stat", "", 0));
        // Old formatted keys map to the new scheme's separators, e.g. segmented
        // `hov:{id}:{i}` and stepper `hov:{id}:l` stay distinct.
        assert_ne!(anim_key("hov:l", "field"), anim_key("hov:r", "field"));
    }

    #[test]
    fn build_lines_tracks_newlines_and_empty_lines() {
        let mut chars = Vec::new();
        let mut lines = Vec::new();
        build_lines_into("a\n\nbc", &mut chars, &mut lines);
        assert_eq!(chars, vec!['a', '\n', '\n', 'b', 'c']);
        assert_eq!(lines, vec![(0, 1), (2, 2), (3, 5)]);
        build_lines_into("", &mut chars, &mut lines);
        assert!(chars.is_empty());
        assert_eq!(lines, vec![(0, 0)]);
    }
}
