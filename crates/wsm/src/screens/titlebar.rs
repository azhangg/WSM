//! Title bar: periodic brand glitch envelope and animated two-tone mark.

use super::*;

// ---------------------------------------------------------------------------
// Title bar
// ---------------------------------------------------------------------------

/// Periodic cyberpunk pixel-distortion pulse for the title-bar brand block.
/// Fires for about 0.62s every ~5.6s; returns 0 outside a burst and 0..1 inside.
pub fn title_glitch(t: f32) -> f32 {
    const PERIOD: f32 = 5.6;
    const BURST: f32 = 0.62;
    const LEAD: f32 = 1.15;
    let phase = (t - LEAD).rem_euclid(PERIOD);
    if phase >= BURST {
        return 0.0;
    }
    let x = phase / BURST;
    let env = (x * std::f32::consts::PI).sin().clamp(0.0, 1.0);
    // Fast stutter so the distortion flickers instead of pulsing smoothly.
    let stutter = 0.55 + 0.45 * ((t * 47.0).sin() * (t * 29.0 + 1.3).cos()).abs();
    (env.powf(0.55) * stutter).clamp(0.0, 1.0)
}

pub(super) fn draw_titlebar(ui: &mut Ui<'_>, v: &mut View, info: &AppInfo<'_>) {
    let w = ui.vp.0;
    let t = ui.time;
    ui.rect_grad(Rect::new(0.0, 0.0, w, TITLEBAR_H), rgb(8, 14, 26), rgb(5, 9, 17), 0.0);
    ui.rect(Rect::new(0.0, TITLEBAR_H - 1.0, w, 1.0), alpha(CYAN, 0.22), 0.0);
    let lx = ((t * 190.0) % (w + 320.0)) - 160.0;
    ui.glow_box(Rect::new(lx, TITLEBAR_H - 2.0, 150.0, 2.0), alpha(CYAN, 0.8), 8.0, 0.45, 0.5);

    // App mark: the static .ico mark brought to life on the title bar — a cyan
    // diagonal and a magenta diagonal crossing in a white-hot core. It floats
    // directly on the bar (no tile fill, no frame); glow, tube brightness and
    // the core breathe out of phase.
    let cx = 30.0;
    let cy = TITLEBAR_H * 0.5;
    let pulse = 0.5 + 0.5 * (t * 2.2).sin();
    let pulse_b = 0.5 + 0.5 * (t * 2.2 + 2.1).sin();
    let breath = 0.5 + 0.5 * (t * 1.5).sin();

    // Soft two-tone aura.
    ui.blob(
        Rect::new(cx - 30.0, cy - 30.0, 60.0, 60.0),
        alpha(rgb(26, 206, 218), 1.0),
        0.14 + 0.10 * breath,
    );
    ui.blob(
        Rect::new(cx - 25.0, cy - 25.0, 50.0, 50.0),
        alpha(rgb(240, 82, 206), 1.0),
        0.06 + 0.05 * pulse_b,
    );

    // Neon halos, then the two colored tubes and their inner highlights.
    let glow_c = 0.08 + 0.06 * pulse;
    let glow_m = 0.08 + 0.06 * pulse_b;
    ui.line_rot(cx, cy, 23.4, 9.2, 0.7853982, alpha(rgb(32, 232, 240), glow_c));
    ui.line_rot(cx, cy, 23.4, 9.2, -0.7853982, alpha(rgb(242, 88, 210), glow_m));
    ui.line_rot(cx, cy, 21.8, 7.2, 0.7853982, alpha(rgb(58, 242, 246), glow_c * 1.3));
    ui.line_rot(cx, cy, 21.8, 7.2, -0.7853982, alpha(rgb(250, 108, 218), glow_m * 1.3));

    let c_line = mix(rgb(50, 233, 238), rgb(112, 251, 250), 0.35 + 0.4 * pulse);
    let m_line = mix(rgb(230, 86, 204), rgb(255, 130, 228), 0.35 + 0.4 * pulse_b);
    ui.line_rot(cx, cy, 20.4, 5.0, 0.7853982, c_line);
    ui.line_rot(cx, cy, 20.4, 5.0, -0.7853982, m_line);
    ui.line_rot(cx, cy, 17.4, 1.0, 0.7853982, alpha(rgb(226, 255, 254), 0.20 + 0.12 * pulse));
    ui.line_rot(cx, cy, 17.4, 1.0, -0.7853982, alpha(rgb(255, 228, 249), 0.20 + 0.12 * pulse_b));

    // White-hot flare where the arms cross.
    ui.blob(
        Rect::new(cx - 11.5, cy - 11.5, 23.0, 23.0),
        alpha(rgb(214, 250, 255), 1.0),
        0.45 + 0.22 * pulse,
    );
    ui.circle(cx, cy, 3.0 + 0.25 * pulse, mix(rgb(240, 252, 255), rgb(255, 255, 255), pulse));

    ui.text(54.0, vcenter_y(cy - 1.0, FontKind::Brand, 21.0), FontKind::Brand, 21.0, rgb(238, 250, 255), "WSM");
    let bw = ui.measure(FontKind::Brand, 21.0, "WSM");
    let sub_x = 54.0 + bw + 10.0;
    let sub = "// NEON SERVICE GRID";
    ui.text(sub_x, vcenter_y(cy + 1.0, FontKind::Head, 12.0), FontKind::Head, 12.0, alpha(CYAN, 0.78), sub);
    let sw = ui.measure(FontKind::Head, 12.0, sub);
    // version tag
    let ver = concat!("v", env!("CARGO_PKG_VERSION"));
    let vx = sub_x + sw + 12.0;
    let mut brand_right = sub_x + sw;
    if vx + 44.0 < w * 0.42 {
        ui.rect_border(Rect::new(vx, cy - 10.0, 46.0, 20.0), alpha(VIOLET, 0.2), alpha(VIOLET, 0.7), 1.0, 4.0);
        ui.text_center(vx + 23.0, vcenter_y(cy, FontKind::Mono, 10.5), FontKind::Mono, 10.5, alpha(rgb(200, 190, 255), 0.95), ver);
        brand_right = vx + 46.0;
    }
    // Admin badge
    if info.admin {
        let ax = vx + 56.0;
        if ax + 70.0 < w * 0.45 {
            let blink = 0.65 + 0.35 * (t * 2.6).sin();
            ui.rect_border(Rect::new(ax, cy - 10.0, 70.0, 20.0), alpha(GREEN, 0.14), alpha(GREEN, 0.65), 1.0, 4.0);
            ui.circle(ax + 11.0, cy, 2.8, alpha(GREEN, blink));
            ui.text(ax + 19.0, vcenter_y(cy, FontKind::Mono, 10.5), FontKind::Mono, 10.5, alpha(GREEN, 0.95), "ADMIN");
            brand_right = ax + 70.0;
        }
    }
    // Pixel-distortion pulse covers the whole brand block (mark, wordmark,
    // subtitle and tags) up to just before the ticker.
    let fx_cap = (w * 0.42 - 6.0).max(60.0).min(w);
    v.title_fx_w = (brand_right + 14.0).min(fx_cap);

    // Center ticker.
    let right_area = 3.0 * TITLEBAR_H;
    let area = Rect::new(w * 0.42, 2.0, (w - right_area - 18.0 - w * 0.42).max(0.0), TITLEBAR_H - 4.0);
    if area.w > 140.0 {
        let ticker = "SYS.UPLINK :: SECURE CHANNEL :: SERVICE ORCHESTRATOR :: CYBER GRID ONLINE :: ";
        let tick_w = ui.measure(FontKind::Mono, 11.0, ticker).max(1.0);
        ui.push_clip(area);
        let off = -((t * 48.0) % tick_w);
        let mut x = area.x + off;
        while x < area.right() {
            ui.text(x, vcenter_y(cy, FontKind::Mono, 11.0), FontKind::Mono, 11.0, alpha(CYAN, 0.4), ticker);
            x += tick_w;
        }
        ui.pop_clip();
    }

    // Window buttons.
    let bw = TITLEBAR_H;
    let bx = w - 3.0 * bw;
    if ui.window_button("win:min", Rect::new(bx, 0.0, bw, TITLEBAR_H), 0) {
        v.cmds.push(UiCmd::WindowMinimize);
    }
    if ui.window_button("win:max", Rect::new(bx + bw, 0.0, bw, TITLEBAR_H), 1) {
        v.cmds.push(UiCmd::WindowMaximize);
    }
    if ui.window_button("win:close", Rect::new(bx + 2.0 * bw, 0.0, bw, TITLEBAR_H), 2) {
        v.cmds.push(UiCmd::WindowClose);
    }
}
