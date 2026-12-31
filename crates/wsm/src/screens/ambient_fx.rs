//! Ambient random FX overlay (local glitch regions and data readout HUD cards).

use super::*;

// ---------------------------------------------------------------------------
// Ambient random FX overlay
// ---------------------------------------------------------------------------
fn fx_hash(seed: u32, k: u32) -> f32 {
    let mut x = seed ^ k.wrapping_mul(0x9E37_79B9).wrapping_add(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x & 0x00FF_FFFF) as f32 / 16_777_216.0
}

fn fx_color(i: u8) -> C {
    match i % 4 {
        0 => CYAN,
        1 => MAGENTA,
        2 => VIOLET,
        _ => mix(GREEN, CYAN, 0.22),
    }
}

fn fx_corners(ui: &mut Ui<'_>, r: Rect, len: f32, thick: f32, col: C) {
    ui.line(r.x, r.y, r.x + len, r.y, thick, col);
    ui.line(r.x, r.y, r.x, r.y + len, thick, col);
    ui.line(r.right(), r.y, r.right() - len, r.y, thick, col);
    ui.line(r.right(), r.y, r.right(), r.y + len, thick, col);
    ui.line(r.x, r.bottom(), r.x + len, r.bottom(), thick, col);
    ui.line(r.x, r.bottom(), r.x, r.bottom() - len, thick, col);
    ui.line(r.right(), r.bottom(), r.right() - len, r.bottom(), thick, col);
    ui.line(r.right(), r.bottom(), r.right(), r.bottom() - len, thick, col);
}

fn fx_digit(seed: u32, salt: u32, slot: u32, target: u32, settled: bool) -> u32 {
    if settled {
        target
    } else {
        ((fx_hash(seed.wrapping_add(salt.wrapping_mul(2_654_435_761)), slot) * 10.0) as u32) % 10
    }
}

pub(super) fn draw_ambient_fx(ui: &mut Ui<'_>, v: &View, vw: f32, vh: f32) {
    for e in &v.ambient.events {
        let env = e.envelope();
        if env <= 0.01 {
            continue;
        }
        let p = e.progress();
        let c = fx_color(e.color);
        let hw = e.w * 0.5;
        let hh = e.h * 0.5;
        let x = e.x.clamp(hw + 24.0, (vw - hw - 24.0).max(hw + 24.0));
        let y = e.y.clamp(hh + 24.0, (vh - hh - 24.0).max(hh + 24.0));
        match e.kind {
            AmbientKind::Glitch => {
                // The composite shader performs the actual tear / pixelation /
                // RGB split inside this rect; the UI adds framing accents.
                let r = Rect::new(x - hw, y - hh, e.w, e.h);
                fx_corners(ui, r, 10.0, 1.4, alpha(c, 0.6 * env));
                let fr = (e.age * 18.0) as u32;
                for k in 0..5u32 {
                    let r1 = fx_hash(e.seed, k * 3 + fr * 17);
                    let r2 = fx_hash(e.seed, k * 5 + fr * 29 + 1);
                    let r3 = fx_hash(e.seed, k * 7 + fr * 13 + 2);
                    let bw = r.w * (0.18 + 0.34 * r3);
                    let bx = r.x + r1 * (r.w - bw);
                    let by = r.y + r2 * (r.h - 3.0);
                    let bh = 1.2 + r3 * 2.2;
                    let bc = if k % 2 == 0 { c } else { mix(c, WHITE, 0.5) };
                    ui.rect(Rect::new(bx, by, bw, bh), alpha(bc, 0.5 * env), 0.0);
                }
                ui.glow_box(Rect::new(r.x + r.w * 0.2, r.y + r.h * 0.4, r.w * 0.5, 2.0), alpha(c, 0.5), 8.0, 0.16 * env, 1.0);
            }
            AmbientKind::DataReadout => {
                let r = Rect::new(x - hw, y - hh, e.w, e.h);
                ui.rect(r, alpha(rgb(6, 14, 26), 0.82 * env), 6.0);
                ui.rect_border(r, alpha(rgb(8, 22, 38), 0.5 * env), alpha(c, 0.55 * env), 1.0, 6.0);
                ui.glow_box(r, alpha(c, 0.38), 12.0, 0.16 * env, 6.0);
                fx_corners(ui, r.inset(5.0, 5.0), 8.0, 1.2, alpha(mix(c, WHITE, 0.3), 0.6 * env));
                ui.rect(Rect::new(r.x, r.y + 7.0, 2.5, (e.h - 14.0) * (0.35 + 0.5 * env)), alpha(c, 0.9 * env), 1.2);
                let settled = ((p - 0.06) / 0.42).clamp(0.0, 1.0) >= 0.999;
                let salt = (e.age * 22.0) as u32;
                let hdr = format!("SYS//{:04X} :: LIVE", e.seed & 0xFFFF);
                ui.text(r.x + 12.0, r.y + 5.0, FontKind::Mono, 9.5, alpha(c, 0.85 * env), &hdr);
                let lat = 8 + (e.seed % 73);
                let sync = 78 + (e.seed >> 7) % 22;
                let frac = (e.seed >> 3) % 10;
                let l0 = fx_digit(e.seed, salt, 1, lat / 10, settled);
                let l1 = fx_digit(e.seed, salt, 2, lat % 10, settled);
                let s0 = fx_digit(e.seed, salt, 3, sync / 10, settled);
                let s1 = fx_digit(e.seed, salt, 4, sync % 10, settled);
                let f0 = fx_digit(e.seed, salt, 5, frac, settled);
                let line = format!("LAT {}{}ms  SYNC {}{}.{}%", l0, l1, s0, s1, f0);
                ui.text_clip(r.x + 12.0, r.y + 19.0, FontKind::Mono, 11.5, alpha(mix(c, WHITE, 0.35), env), &line, e.w - 22.0);
                let settle = ((p - 0.06) / 0.42).clamp(0.0, 1.0);
                let track = Rect::new(r.x + 12.0, r.bottom() - 9.0, e.w - 24.0, 3.0);
                ui.rect(track, alpha(c, 0.16 * env), 1.0);
                let fw = track.w * (0.18 + 0.82 * settle);
                ui.rect(Rect::new(track.x, track.y, fw, track.h), alpha(c, 0.85 * env), 1.0);
                ui.glow_box(Rect::new(track.x, track.y, fw, track.h), alpha(c, 0.5), 7.0, 0.25 * env, 1.0);
                let sweep = (e.age * 0.42 + fx_hash(e.seed, 9)) % 1.0;
                let sx = r.x + 10.0 + sweep * (e.w - 20.0);
                ui.push_clip(r.inset(1.0, 1.0));
                ui.glow_box(Rect::new(sx - 1.0, r.y + 4.0, 2.0, e.h - 8.0), alpha(c, 0.45), 8.0, 0.22 * env, 1.0);
                ui.pop_clip();
            }
        }
    }
}
