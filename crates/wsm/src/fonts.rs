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

pub struct TextSystem {
    fonts: Fonts,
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
            fonts,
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
        let font = &self.fonts.slots[slot as usize];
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
        let slots = kind.slots();
        for &slot in slots {
            let font = &self.fonts.slots[slot as usize];
            if font.lookup_glyph_index(ch) != 0 {
                return self.glyph_slot(slot, ch, px);
            }
        }
        // Nothing has the glyph: use a space-like empty advance from the primary font.
        let font = &self.fonts.slots[slots[0] as usize];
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
        if let Some(lm) = self.fonts.slots[slot].horizontal_line_metrics(px as f32) {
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
        let mut w = 0.0f32;
        for ch in text.chars() {
            if ch == '\n' {
                continue;
            }
            let ch = if ch == '\t' { ' ' } else { ch };
            let g = self.glyph(kind, ch, px);
            w += g.advance / s;
        }
        w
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
