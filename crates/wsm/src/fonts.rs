//! Font loading, glyph rasterization (fontdue), atlas packing and text layout.
//! Deliberately simple: per-character layout with CJK fallback, no complex shaping.

use std::collections::HashMap;
use std::path::PathBuf;

use fontdue::{Font, FontSettings};
use wgpu::{Device, Extent3d, Origin3d, Queue, TexelCopyBufferLayout, TexelCopyTextureInfo};

pub const ATLAS_SIZE: u32 = 2048;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FontKind {
    /// Chinese + Latin body text (YaHei).
    Body,
    /// Bold body / CJK headings (YaHei Bold).
    BodyBold,
    /// Latin brand / big numbers (Audiowide), CJK falls back to bold body.
    Brand,
    /// Latin headings / labels (Rajdhani SemiBold), CJK falls back to bold body.
    Head,
    /// Monospace Latin (Share Tech Mono), CJK falls back to body.
    Mono,
}

impl FontKind {
    fn slots(self) -> &'static [u8] {
        match self {
            FontKind::Body => &[0],
            FontKind::BodyBold => &[1],
            FontKind::Brand => &[2, 1],
            FontKind::Head => &[3, 1],
            FontKind::Mono => &[4, 0],
        }
    }
    pub fn line_h(self) -> f32 {
        match self {
            FontKind::Brand => 1.22,
            FontKind::Head => 1.24,
            FontKind::Mono => 1.3,
            FontKind::Body | FontKind::BodyBold => 1.42,
        }
    }
}

fn read_first(dir: &PathBuf, names: &[&str]) -> Option<Vec<u8>> {
    for n in names {
        if let Ok(b) = std::fs::read(dir.join(n)) {
            if !b.is_empty() {
                return Some(b);
            }
        }
    }
    None
}

fn asset_font_dir() -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("assets").join("fonts"));
            cands.push(dir.join("..").join("assets").join("fonts"));
            cands.push(dir.join("..").join("..").join("assets").join("fonts"));
            cands.push(
                dir.join("..")
                    .join("..")
                    .join("..")
                    .join("assets")
                    .join("fonts"),
            );
        }
    }
    cands.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets")
            .join("fonts"),
    );
    if let Ok(cwd) = std::env::current_dir() {
        cands.push(cwd.join("assets").join("fonts"));
    }
    cands.into_iter().find(|p| p.is_dir())
}

fn make_font(bytes: &[u8]) -> Option<Font> {
    Font::from_bytes(bytes, FontSettings::default()).ok()
}

struct Fonts {
    /// 0 = body, 1 = body bold, 2 = brand, 3 = head, 4 = mono
    slots: Vec<Font>,
}

impl Fonts {
    fn load() -> Self {
        let sys_dir = PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()))
            .join("Fonts");
        let asset_dir = asset_font_dir();

        let body_bytes = read_first(
            &sys_dir,
            &["msyh.ttc", "msyh.ttf", "Deng.ttf", "simhei.ttf", "simsun.ttc", "segoeui.ttf"],
        )
        .expect("WSM: 找不到可用的系统字体（msyh.ttc / simhei.ttf / segoeui.ttf）");
        let bold_bytes = read_first(&sys_dir, &["msyhbd.ttc", "msyhbd.ttf", "simhei.ttf"])
            .unwrap_or_else(|| body_bytes.clone());

        let pick = |assets: &[&str], sys: &[&str], fallback: &[u8]| -> Font {
            let bytes = asset_dir
                .as_ref()
                .and_then(|d| read_first(d, assets))
                .or_else(|| read_first(&sys_dir, sys));
            match bytes.as_deref().and_then(make_font) {
                Some(f) => f,
                None => make_font(fallback).expect("fallback font must parse"),
            }
        };

        let brand = pick(
            &["Audiowide-Regular.ttf", "Michroma-Regular.ttf"],
            &["bahnschrift.ttf", "segoeuib.ttf", "arialbd.ttf"],
            &bold_bytes,
        );
        let head = pick(
            &["Rajdhani-SemiBold.ttf", "Rajdhani-Bold.ttf"],
            &["bahnschrift.ttf", "segoeuib.ttf", "arialbd.ttf"],
            &bold_bytes,
        );
        let mono = pick(
            &["ShareTechMono-Regular.ttf"],
            &["consola.ttf", "cour.ttf", "lucon.ttf"],
            &body_bytes,
        );
        let body = make_font(&body_bytes).expect("body font must parse");
        let body_bold = make_font(&bold_bytes).unwrap_or_else(|| make_font(&body_bytes).unwrap());
        Fonts {
            slots: vec![body, body_bold, brand, head, mono],
        }
    }
}

#[derive(Clone, Copy)]
struct Glyph {
    empty: bool,
    uv: [f32; 4],
    xmin: i32,
    ymax: i32,
    w: u16, // bitmap size, physical px
    h: u16,
    advance: f32, // physical px
}

/// Sentinel stored in `slot_cache` for characters no font can render.
const NO_SLOT: u8 = u8::MAX;

/// Key for the string-width cache: font kind, physical px, scale bits, FNV-1a
/// hash and byte length. The cached string is compared on hit, so a hash
/// collision can never return a wrong width.
type StrWidthKey = (u8, u16, u32, u64, u32);

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Hot-path text metrics: resolves fallback slots once and caches per-glyph
/// advances plus whole-string widths so repeated labels never touch fontdue.
struct GlyphMetrics {
    fonts: Fonts,
    /// (kind, char) -> slot index (or `NO_SLOT` when the glyph is missing).
    slot_cache: HashMap<(FontKind, char), u8>,
    /// (kind, char, physical px) -> physical advance in px.
    width_cache: HashMap<(FontKind, char, u16), f32>,
    /// Whole-string widths (logical px) for the current scale.
    text_width_cache: HashMap<StrWidthKey, (Box<str>, f32)>,
    text_width_scale: f32,
}

impl GlyphMetrics {
    fn new(fonts: Fonts) -> Self {
        Self {
            fonts,
            slot_cache: HashMap::new(),
            width_cache: HashMap::new(),
            text_width_cache: HashMap::new(),
            text_width_scale: f32::NAN,
        }
    }

    fn resolve_slot(&mut self, kind: FontKind, ch: char) -> u8 {
        if let Some(&slot) = self.slot_cache.get(&(kind, ch)) {
            return slot;
        }
        let mut found = NO_SLOT;
        for &slot in kind.slots() {
            if self.fonts.slots[slot as usize].lookup_glyph_index(ch) != 0 {
                found = slot;
                break;
            }
        }
        self.slot_cache.insert((kind, ch), found);
        found
    }

    /// Physical glyph advance (px) without rasterizing; identical to
    /// `Metrics::advance_width` produced by `glyph_slot`.
    fn glyph_advance(&mut self, kind: FontKind, ch: char, px: u16) -> f32 {
        if let Some(&w) = self.width_cache.get(&(kind, ch, px)) {
            return w;
        }
        let slot = self.resolve_slot(kind, ch);
        let w = if slot != NO_SLOT {
            self.fonts.slots[slot as usize]
                .metrics(ch, px as f32)
                .advance_width
        } else {
            // Nothing has the glyph: use a space-like advance from the primary font.
            let font = &self.fonts.slots[kind.slots()[0] as usize];
            font.metrics(' ', px as f32).advance_width
        };
        self.width_cache.insert((kind, ch, px), w);
        w
    }

    fn measure(&mut self, kind: FontKind, px: u16, s: f32, text: &str) -> f32 {
        if self.text_width_scale != s {
            self.text_width_cache.clear();
            self.text_width_scale = s;
        }
        let key: StrWidthKey = (
            kind as u8,
            px,
            s.to_bits(),
            fnv1a64(text.as_bytes()),
            text.len() as u32,
        );
        if let Some((cached, w)) = self.text_width_cache.get(&key) {
            if &**cached == text {
                return *w;
            }
        }
        let mut w = 0.0f32;
        for ch in text.chars() {
            if ch == '\n' {
                continue;
            }
            let ch = if ch == '\t' { ' ' } else { ch };
            w += self.glyph_advance(kind, ch, px) / s;
        }
        if self.text_width_cache.len() >= 4096 {
            self.text_width_cache.clear();
        }
        self.text_width_cache.insert(key, (text.into(), w));
        w
    }

    fn measure_chars(&mut self, kind: FontKind, px: u16, s: f32, chars: &[char]) -> f32 {
        let mut w = 0.0f32;
        for &ch in chars {
            if ch == '\n' {
                continue;
            }
            let ch = if ch == '\t' { ' ' } else { ch };
            w += self.glyph_advance(kind, ch, px) / s;
        }
        w
    }

    fn measure_char(&mut self, kind: FontKind, px: u16, s: f32, ch: char) -> f32 {
        if ch == '\n' {
            return 0.0;
        }
        let ch = if ch == '\t' { ' ' } else { ch };
        self.glyph_advance(kind, ch, px) / s
    }
}

pub struct TextSystem {
    metrics: GlyphMetrics,
    cache: HashMap<(u8, u32, u16), Glyph>,
    pen_x: u32,
    pen_y: u32,
    row_h: u32,
    pending: Vec<(u32, u32, u32, u32, Vec<u8>)>,
    texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    /// Logical px -> physical px factor, updated every frame by the app.
    pub scale: f32,
}

impl TextSystem {
    pub fn new(device: &Device) -> Self {
        let fonts = Fonts::load();
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph-atlas"),
            size: Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            metrics: GlyphMetrics::new(fonts),
            cache: HashMap::new(),
            pen_x: 0,
            pen_y: 0,
            row_h: 0,
            pending: Vec::new(),
            view,
            texture,
            scale: 1.0,
        }
    }

    fn px_size(&self, size: f32) -> u16 {
        ((size * self.scale).round() as i32).clamp(6, 220) as u16
    }

    /// Look up (and rasterize/pack if needed) the glyph for `ch` within `slot`.
    fn glyph_slot(&mut self, slot: u8, ch: char, px: u16) -> Glyph {
        let key = (slot, ch as u32, px);
        if let Some(g) = self.cache.get(&key) {
            return *g;
        }
        let font = &self.metrics.fonts.slots[slot as usize];
        let glyph_index = font.lookup_glyph_index(ch);
        let mut g = Glyph {
            empty: true,
            uv: [0.0; 4],
            xmin: 0,
            ymax: 0,
            w: 0,
            h: 0,
            advance: 0.0,
        };
        if glyph_index != 0 {
            let (metrics, bitmap) = font.rasterize_indexed(glyph_index, px as f32);
            let bw = metrics.width as u32;
            let bh = metrics.height as u32;
            g.advance = metrics.advance_width;
            g.xmin = metrics.xmin;
            g.ymax = metrics.ymin + metrics.height as i32;
            if bw > 0 && bh > 0 && !bitmap.is_empty() {
                // Shelf packing with 1px padding.
                if self.pen_x + bw + 2 > ATLAS_SIZE {
                    self.pen_x = 0;
                    self.pen_y += self.row_h + 1;
                    self.row_h = 0;
                }
                if self.pen_y + bh + 1 > ATLAS_SIZE {
                    // Atlas full: reset (extremely rare in practice).
                    self.cache.clear();
                    self.pen_x = 0;
                    self.pen_y = 0;
                    self.row_h = 0;
                }
                let ax = self.pen_x;
                let ay = self.pen_y;
                self.pen_x += bw + 1;
                self.row_h = self.row_h.max(bh);
                self.pending.push((ax, ay, bw, bh, bitmap));
                g.empty = false;
                g.w = bw as u16;
                g.h = bh as u16;
                g.uv = [
                    ax as f32 / ATLAS_SIZE as f32,
                    ay as f32 / ATLAS_SIZE as f32,
                    (ax + bw) as f32 / ATLAS_SIZE as f32,
                    (ay + bh) as f32 / ATLAS_SIZE as f32,
                ];
            }
        }
        self.cache.insert(key, g);
        g
    }

    fn glyph(&mut self, kind: FontKind, ch: char, px: u16) -> Glyph {
        let slot = self.metrics.resolve_slot(kind, ch);
        if slot != NO_SLOT {
            return self.glyph_slot(slot, ch, px);
        }
        // Nothing has the glyph: use a space-like empty advance from the primary font.
        let font = &self.metrics.fonts.slots[kind.slots()[0] as usize];
        let m = font.metrics(' ', px as f32);
        Glyph {
            empty: true,
            uv: [0.0; 4],
            xmin: 0,
            ymax: 0,
            w: 0,
            h: 0,
            advance: m.advance_width,
        }
    }

    fn vmetrics(&self, kind: FontKind, px: u16) -> (f32, f32) {
        let slot = kind.slots()[0] as usize;
        if let Some(lm) = self.metrics.fonts.slots[slot].horizontal_line_metrics(px as f32) {
            (lm.ascent, lm.descent)
        } else {
            (px as f32 * 0.88, -(px as f32) * 0.24)
        }
    }

    /// Distance from the top of the line box to the baseline, in logical px.
    pub fn ascent(&self, kind: FontKind, size: f32) -> f32 {
        let px = self.px_size(size);
        let (asc, desc) = self.vmetrics(kind, px);
        let s = self.scale.max(0.01);
        let box_h = size * kind.line_h();
        let total = (asc - desc) / s; // descent is negative in fontdue
        let half_lead = ((box_h - total) * 0.5).max(0.0);
        half_lead + asc / s
    }

    pub fn measure(&mut self, kind: FontKind, size: f32, text: &str) -> f32 {
        let px = self.px_size(size);
        let s = self.scale.max(0.01);
        self.metrics.measure(kind, px, s, text)
    }

    /// Logical width of a single character (same semantics as `measure` on a
    /// one-character string: `\n` is zero-width, `\t` measures as a space).
    pub fn measure_char(&mut self, kind: FontKind, size: f32, ch: char) -> f32 {
        let px = self.px_size(size);
        let s = self.scale.max(0.01);
        self.metrics.measure_char(kind, px, s, ch)
    }

    /// Logical width of a run of characters already split out of a string.
    pub fn measure_chars(&mut self, kind: FontKind, size: f32, chars: &[char]) -> f32 {
        let px = self.px_size(size);
        let s = self.scale.max(0.01);
        self.metrics.measure_chars(kind, px, s, chars)
    }

    /// Lay out a single line at (x, y_top). Returns the pen x after the text.
    #[allow(clippy::too_many_arguments)]
    pub fn layout_line(
        &mut self,
        text: &str,
        kind: FontKind,
        size: f32,
        color: [f32; 4],
        x: f32,
        y_top: f32,
        clip: [f32; 4],
        out: &mut Vec<crate::gfx::TextInst>,
    ) -> f32 {
        let px = self.px_size(size);
        let s = self.scale.max(0.01);
        // Snap the baseline and every glyph origin to the physical pixel grid so
        // glyphs are copied 1:1 from the atlas instead of being resampled.
        let baseline_px = ((y_top + self.ascent(kind, size)) * s).round();
        let mut pen_px = x * s;
        for ch in text.chars() {
            let ch = if ch == '\t' { ' ' } else { ch };
            if ch == '\n' || ch == '\r' {
                continue;
            }
            let g = self.glyph(kind, ch, px);
            if !g.empty {
                let gx = (pen_px + g.xmin as f32).round();
                let gy = (baseline_px - g.ymax as f32).round();
                out.push(crate::gfx::TextInst {
                    rect: [gx / s, gy / s, g.w as f32 / s, g.h as f32 / s],
                    uv: g.uv,
                    color,
                    clip,
                });
            }
            pen_px += g.advance;
        }
        pen_px / s
    }

    /// Like `layout_line`, but for characters that were already split out of a
    /// string (avoids building a temporary `String` per line).
    #[allow(clippy::too_many_arguments)]
    pub fn layout_chars(
        &mut self,
        chars: &[char],
        kind: FontKind,
        size: f32,
        color: [f32; 4],
        x: f32,
        y_top: f32,
        clip: [f32; 4],
        out: &mut Vec<crate::gfx::TextInst>,
    ) -> f32 {
        let px = self.px_size(size);
        let s = self.scale.max(0.01);
        let baseline_px = ((y_top + self.ascent(kind, size)) * s).round();
        let mut pen_px = x * s;
        for &ch in chars {
            let ch = if ch == '\t' { ' ' } else { ch };
            if ch == '\n' || ch == '\r' {
                continue;
            }
            let g = self.glyph(kind, ch, px);
            if !g.empty {
                let gx = (pen_px + g.xmin as f32).round();
                let gy = (baseline_px - g.ymax as f32).round();
                out.push(crate::gfx::TextInst {
                    rect: [gx / s, gy / s, g.w as f32 / s, g.h as f32 / s],
                    uv: g.uv,
                    color,
                    clip,
                });
            }
            pen_px += g.advance;
        }
        pen_px / s
    }

    /// Upload pending glyph bitmaps to the atlas texture.
    pub fn upload(&mut self, queue: &Queue) {
        if self.pending.is_empty() {
            return;
        }
        for (x, y, w, h, data) in self.pending.drain(..) {
            queue.write_texture(
                TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &data,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w),
                    rows_per_image: Some(h),
                },
                Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::catch_unwind;

    fn load_metrics() -> Option<GlyphMetrics> {
        match catch_unwind(Fonts::load) {
            Ok(fonts) => Some(GlyphMetrics::new(fonts)),
            Err(_) => None,
        }
    }

    fn test_px_size(scale: f32, size: f32) -> u16 {
        ((size * scale).round() as i32).clamp(6, 220) as u16
    }

    /// Reference measurement using fontdue metrics directly (mimics the old
    /// uncached `TextSystem::measure` + `glyph` fallback path).
    fn raw_measure(fonts: &Fonts, kind: FontKind, px: u16, s: f32, text: &str) -> f32 {
        let mut w = 0.0f32;
        for ch in text.chars() {
            if ch == '\n' {
                continue;
            }
            let ch = if ch == '\t' { ' ' } else { ch };
            let mut adv = None;
            for &slot in kind.slots() {
                let font = &fonts.slots[slot as usize];
                if font.lookup_glyph_index(ch) != 0 {
                    adv = Some(font.metrics(ch, px as f32).advance_width);
                    break;
                }
            }
            let adv = adv.unwrap_or_else(|| {
                fonts.slots[kind.slots()[0] as usize]
                    .metrics(' ', px as f32)
                    .advance_width
            });
            w += adv / s;
        }
        w
    }

    #[test]
    fn cached_widths_match_direct_metrics() {
        let Some(mut m) = load_metrics() else {
            return;
        };
        let samples = [
            "",
            "WSM // Neon Service Grid",
            "服务名称 abc",
            "a\tb\nc",
            "…•—%",
            "PID 12345",
        ];
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            for size in [10.0f32, 13.5, 21.0] {
                let px = test_px_size(scale, size);
                let s = scale.max(0.01);
                for text in samples {
                    let direct = raw_measure(&m.fonts, FontKind::Body, px, s, text);
                    let cached = m.measure(FontKind::Body, px, s, text);
                    assert_eq!(
                        direct.to_bits(),
                        cached.to_bits(),
                        "{text:?} size={size} scale={scale}"
                    );
                    // Second call hits the string cache and must be identical.
                    assert_eq!(
                        cached.to_bits(),
                        m.measure(FontKind::Body, px, s, text).to_bits()
                    );
                    let chars: Vec<char> = text.chars().collect();
                    let per_chars = m.measure_chars(FontKind::Body, px, s, &chars);
                    assert_eq!(direct.to_bits(), per_chars.to_bits(), "chars {text:?}");
                    let mut acc = 0.0f32;
                    for &ch in &chars {
                        acc += m.measure_char(FontKind::Body, px, s, ch);
                    }
                    assert_eq!(direct.to_bits(), acc.to_bits(), "char {text:?}");
                }
            }
        }
    }

    #[test]
    fn rasterized_advance_matches_metric_advance() {
        let Some(mut m) = load_metrics() else {
            return;
        };
        for kind in [
            FontKind::Body,
            FontKind::BodyBold,
            FontKind::Brand,
            FontKind::Head,
            FontKind::Mono,
        ] {
            for ch in ['A', 'g', 'W', '服', '…', '•'] {
                let slot = m.resolve_slot(kind, ch);
                if slot == NO_SLOT {
                    continue;
                }
                let px = 24u16;
                let font = &m.fonts.slots[slot as usize];
                let glyph_index = font.lookup_glyph_index(ch);
                let (metrics, _) = font.rasterize_indexed(glyph_index, px as f32);
                let adv = m.glyph_advance(kind, ch, px);
                assert_eq!(
                    metrics.advance_width.to_bits(),
                    adv.to_bits(),
                    "{kind:?} {ch}"
                );
            }
        }
    }
}
