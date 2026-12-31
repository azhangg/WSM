//! Main screen drawing: title bar, service sidebar, detail header, tabs, overview,
//! logs, status bar, toasts. Config tab and modals live in `screens_form.rs`.

use wsm_core::model::*;

use crate::backend::{ActionKind, BackendAction};
use crate::fonts::FontKind;
use crate::fx::AmbientKind;
use crate::theme::*;
use crate::ui::*;
use crate::view::*;

pub struct AppInfo {
    pub gpu: String,
    pub fps: f32,
    pub clock: String,
    pub admin: bool,
}

pub fn vcenter_y(cy: f32, kind: FontKind, size: f32) -> f32 {
    cy - size * kind.line_h() * 0.5
}

pub fn fmt_uptime(started_unix_ms: u64) -> String {
    if started_unix_ms == 0 {
        return "—".into();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let secs = now.saturating_sub(started_unix_ms) / 1000;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 99 {
        format!("{:02}d {:02}:{:02}", h / 24, h % 24, m)
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

fn fmt_unix_ms(ms: Option<u64>) -> String {
    match ms {
        Some(ms) if ms > 0 => {
            use chrono::TimeZone;
            match chrono::Local.timestamp_millis_opt(ms as i64) {
                chrono::LocalResult::Single(dt) => dt.format("%m-%d %H:%M:%S").to_string(),
                _ => "—".into(),
            }
        }
        _ => "—".into(),
    }
}

pub fn draw(ui: &mut Ui<'_>, v: &mut View, info: &AppInfo) {
    let (vw, vh) = ui.vp;
    // One-shot CRT sweep when a modal opens or closes (system event).
    let modal_now = v.modal.is_some();
    if modal_now != v.modal_was_open {
        v.modal_was_open = modal_now;
        v.trigger_system_crt(if modal_now { 0.72 } else { 0.5 }, ui.time * 43.0);
    }
    v.dim_target = if modal_now { 1.0 } else { 0.0 };
    // Main screen (interaction disabled while a modal is open).
    let modal_open = modal_now;
    if modal_open {
        ui.input_enabled = false;
    }
    draw_titlebar(ui, v, info);
    let main_y = TITLEBAR_H;
    let main_h = (vh - TITLEBAR_H - STATUSBAR_H).max(100.0);
    draw_sidebar(ui, v, Rect::new(0.0, main_y, SIDEBAR_W, main_h));
    draw_detail(ui, v, Rect::new(SIDEBAR_W, main_y, vw - SIDEBAR_W, main_h));
    draw_statusbar(ui, v, info, Rect::new(0.0, vh - STATUSBAR_H, vw, STATUSBAR_H));
    ui.input_enabled = true;

    // Random ambient FX overlay (non-interactive, below modals / toasts).
    draw_ambient_fx(ui, v, vw, vh);

    if v.dim > 0.01 {
        ui.rect(
            Rect::new(0.0, TITLEBAR_H, vw, vh - TITLEBAR_H - STATUSBAR_H),
            alpha(INK, 0.66 * v.dim),
            0.0,
        );
    }
    if modal_open {
        ui.set_layer(1);
        crate::screens_form::draw_modal(ui, v, info);
    }

    // Toasts float above everything and never take clicks.
    ui.set_layer(2);
    let prev = ui.input_enabled;
    ui.input_enabled = false;
    draw_toasts(ui, v, vw, vh);
    ui.input_enabled = prev;
}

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

fn draw_titlebar(ui: &mut Ui<'_>, v: &mut View, info: &AppInfo) {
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

// ---------------------------------------------------------------------------
// Sidebar
// ---------------------------------------------------------------------------
fn draw_sidebar(ui: &mut Ui<'_>, v: &mut View, r: Rect) {
    ui.rect(r, alpha(rgb(8, 14, 25), 0.94), 0.0);
    ui.rect(Rect::new(r.right() - 1.0, r.y, 1.0, r.h), alpha(CYAN, 0.2), 0.0);
    let pad = 14.0;
    let x = r.x + pad;
    let w = r.w - 2.0 * pad;
    let mut y = r.y + 14.0;

    // Search input.
    let sr = Rect::new(x, y, w, 38.0);
    if ui.text_input("side.search", &mut v.search, Rect::new(sr.x, sr.y, sr.w, sr.h), InputOpts { placeholder: "搜索服务名 / 显示名   (Ctrl+F)", ..Default::default() }) {
        v.recompute_visible();
        v.sidebar_scroll = 0.0;
    }
    // magnifier icon on the right side of the search box
    let mx = sr.right() - 20.0;
    let my = sr.cy() - 1.0;
    ui.ring(mx, my, 4.6, 1.5, alpha(CYAN, 0.6));
    ui.line(mx + 3.4, my + 3.4, mx + 7.2, my + 7.2, 1.6, alpha(CYAN, 0.7));
    y += 46.0;

    // Filter chips.
    let mut cx = x;
    let filters = [Filter::All, Filter::Running, Filter::Stopped, Filter::Hosted];
    for f in filters {
        let label = f.label();
        let tw = ui.measure(FontKind::Body, 13.0, label);
        let chip = Rect::new(cx, y, tw + 24.0, 28.0);
        let selected = v.filter == f;
        let hovered = ui.hovered(chip);
        let hov = ui.anim(&format!("chip:{label}"), if hovered { 1.0 } else { 0.0 });
        if selected {
            ui.rect_grad_border(chip, alpha(CYAN, 0.26), alpha(VIOLET, 0.16), alpha(CYAN, 0.9), 1.0, 14.0);
            ui.glow_box(chip, alpha(CYAN, 0.4), 10.0, 0.2, 14.0);
        } else {
            ui.rect_border(chip, alpha(CYAN, 0.04 + 0.07 * hov), alpha(CYAN, 0.2 + 0.3 * hov), 1.0, 14.0);
        }
        let col = if selected { mix(CYAN_SOFT, WHITE, 0.3) } else { mix(TEXT_DIM, TEXT, hov) };
        ui.text_center(chip.cx(), vcenter_y(chip.cy(), FontKind::Body, 13.0), if selected { FontKind::BodyBold } else { FontKind::Body }, 12.0, col, label);
        if hovered && ui.input.clicked && !selected {
            v.filter = f;
            v.recompute_visible();
            v.sidebar_scroll = 0.0;
        }
        cx += chip.w + 7.0;
    }
    y += 41.0;

    // Stats row.
    let total = v.services.len();
    let running = v.services.iter().filter(|s| s.state == STATE_RUNNING).count();
    let stopped = v.services.iter().filter(|s| s.state == STATE_STOPPED).count();
    let hosted = v.services.iter().filter(|s| s.hosted_hint).count();
    let stats = format!("TOTAL {total}  RUN {running}  STOP {stopped}  HOST {hosted}");
    ui.text(x, y, FontKind::Mono, 11.0, alpha(TEXT_FAINT, 1.0), &stats);
    let live = if v.backend_online { "● LIVE" } else { "○ OFFLINE" };
    let live_col = if v.backend_online { alpha(GREEN, 0.75 + 0.25 * (ui.time * 2.4).sin()) } else { RED };
    ui.text_right(r.right() - pad, y, FontKind::Mono, 11.0, live_col, live);
    y += 22.0;
    ui.rect(Rect::new(x, y, w, 1.0), alpha(CYAN, 0.16), 0.0);
    y += 10.0;

    // List viewport (full height of the sidebar; the deploy entry lives on the
    // home screen and behind the back button of the detail header).
    let list = Rect::new(r.x + 6.0, y, r.w - 12.0, r.bottom() - y - 8.0);
    if list.h < 40.0 {
        return;
    }
    let pitch = 68.0;
    let content_h = v.visible.len() as f32 * pitch + 8.0;
    ui.scroll_begin("sidebar", list, content_h, &mut v.sidebar_scroll);

    // Ensure the selected row is visible when navigating with the keyboard.
    if v.scroll_to_selected {
        if let Some(sel) = &v.selected {
            if let Some(pos) = v.visible.iter().position(|&i| &v.services[i].name == sel) {
                let top = pos as f32 * pitch + 4.0;
                let bottom = top + 62.0;
                let inner_h = list.h - 4.0;
                if top < v.sidebar_scroll {
                    v.sidebar_scroll = top;
                } else if bottom > v.sidebar_scroll + inner_h {
                    v.sidebar_scroll = bottom - inner_h;
                }
            }
        }
        v.scroll_to_selected = false;
        let max_off = (content_h - list.h).max(0.0);
        v.sidebar_scroll = v.sidebar_scroll.clamp(0.0, max_off);
    }

    if v.visible.is_empty() {
        let msg = if v.services.is_empty() { "扫描服务中…" } else { "没有匹配的服务" };
        ui.text_center(list.cx(), list.y + list.h * 0.32, FontKind::Body, 13.0, TEXT_FAINT, msg);
        ui.text_center(list.cx(), list.y + list.h * 0.32 + 22.0, FontKind::Mono, 10.0, alpha(CYAN, 0.4), "NO SIGNAL // ADJUST FILTER");
        return;
    }

    ui.push_clip(list);
    let first = ((v.sidebar_scroll / pitch).floor() as i64 - 1).max(0) as usize;
    let last = (((v.sidebar_scroll + list.h) / pitch).ceil() as usize + 1).min(v.visible.len());
    let mut pending: Option<String> = None;
    let mut pending_burst: Option<(f32, f32, f32, f32, u32)> = None;
    let mut hover_row: Option<usize> = None;

    for pos in first..last {
        let svc_idx = v.visible[pos];
        let svc = &v.services[svc_idx];
        let row = Rect::new(list.x + 2.0, list.y + 4.0 + pos as f32 * pitch - v.sidebar_scroll, list.w - 6.0, 62.0);
        let is_sel = v.selected.as_deref() == Some(svc.name.as_str());
        let hovered = ui.hovered(row);
        if hovered {
            hover_row = Some(pos);
        }
        let sel_k = ui.anim(&format!("rowsel:{}", svc.name), if is_sel { 1.0 } else { 0.0 });
        let hov_k = ui.anim(&format!("rowhov:{}", svc.name), if hovered { 1.0 } else { 0.0 });
        let press_k = ui.anim(&format!("rowpress:{}", svc.name), if hovered && ui.input.mouse_down { 1.0 } else { 0.0 });
        let clicked_row = hovered && ui.input.clicked && !is_sel;
        let click_k = ui.pulse_key(&format!("rowclick:{}", svc.name), clicked_row, 0.34);

        // Row background (contracts slightly while pressed).
        let row_d = row.inset(press_k * 1.2, press_k * 0.6);
        let base_a = 0.32 + 0.22 * hov_k + 0.2 * sel_k + 0.06 * press_k;
        ui.rect(row_d, alpha(rgb(16, 30, 50), base_a), 7.0);
        if sel_k > 0.01 {
            ui.rect_grad_h(row_d, alpha(CYAN, 0.2 * sel_k), alpha(CYAN, 0.02 * sel_k), 7.0);
            ui.rect_border(row_d, [0.0; 4], alpha(CYAN, 0.6 * sel_k), 1.0, 7.0);
            let sp = 0.5 + 0.5 * (ui.time * 3.0).sin();
            ui.glow_box(row_d, alpha(CYAN, 0.4), 12.0 + 3.0 * sp, 0.20 * sel_k, 7.0);
            // left selection bar
            let pulse = 0.75 + 0.25 * (ui.time * 3.0).sin();
            let bar = Rect::new(row.x - 1.0 * hov_k, row.y + 8.0, 3.0 + 1.0 * hov_k, row.h - 16.0);
            ui.rect(bar, alpha(CYAN, sel_k), 1.5);
            ui.glow_box(bar, alpha(CYAN, 0.7), 9.0, 0.45 * sel_k * pulse, 1.5);
        } else if hov_k > 0.01 {
            ui.rect_border(row_d, [0.0; 4], alpha(CYAN, 0.28 * hov_k), 1.0, 7.0);
        }
        // Hover/focus sheen sweeping across the row.
        if hov_k > 0.02 || sel_k > 0.02 {
            let sweep = (ui.time * 0.55 + pos as f32 * 0.37).fract();
            let sx = row.x - 24.0 + sweep * (row.w + 48.0);
            ui.push_clip(row_d.inset(1.0, 1.0));
            ui.glow_box(
                Rect::new(sx - 1.2, row.y + 5.0, 2.4, row.h - 10.0),
                alpha(mix(CYAN, WHITE, 0.3), 0.16 * hov_k + 0.08 * sel_k),
                11.0,
                0.3 * hov_k + 0.14 * sel_k,
                1.2,
            );
            ui.pop_clip();
        }
        // Click ripple from the pointer.
        if click_k > 0.001 {
            let p = 1.0 - click_k;
            let (mx, my) = ui.input.press_pos;
            let cx = mx.clamp(row.x + 12.0, row.right() - 12.0);
            let cy = my.clamp(row.y + 8.0, row.bottom() - 8.0);
            ui.push_clip(row_d.inset(0.5, 0.5));
            ui.ring(cx, cy, 5.0 + 30.0 * p, 1.8, alpha(CYAN, 0.5 * click_k));
            ui.add_circle_glow(cx, cy, 14.0 + 16.0 * p, alpha(CYAN, 1.0), 0.18 * click_k);
            ui.pop_clip();
        }

        // Status indicator.
        let col = status_color(svc.state);
        let dx = row.x + 22.0;
        let dy = row.cy();
        if svc.state == STATE_RUNNING {
            let pulse = 0.65 + 0.35 * (ui.time * 2.8 + pos as f32 * 0.7).sin();
            ui.add_circle_glow(dx, dy, 14.0, alpha(col, 1.0), 0.55 * pulse);
            ui.circle(dx, dy, 4.6, col);
            ui.circle(dx, dy, 2.0, rgb(235, 255, 248));
        } else if svc.is_pending() {
            let ang = (ui.time * 2.2 + pos as f32 * 0.4).fract();
            ui.add_circle_glow(dx, dy, 13.0, alpha(col, 1.0), 0.45);
            ui.ring(dx, dy, 7.0, 2.0, alpha(col, 0.25));
            ui.arc(dx, dy, 7.0, 2.4, ang, ang + 0.28, col);
            ui.circle(dx, dy, 2.6, col);
        } else if svc.state == STATE_PAUSED {
            ui.add_circle_glow(dx, dy, 12.0, alpha(col, 1.0), 0.3);
            ui.ring(dx, dy, 4.6, 2.0, col);
        } else {
            ui.ring(dx, dy, 4.6, 1.8, alpha(col, 0.9));
        }

        // Text block.
        let tx = row.x + 42.0;
        let right_pad = 54.0;
        let max_text = row.right() - tx - right_pad;
        let name = if svc.display_name.trim().is_empty() { svc.name.as_str() } else { svc.display_name.as_str() };
        let name_col = mix(TEXT, WHITE, sel_k);
        ui.text_clip(tx, row.y + 9.0, FontKind::BodyBold, 15.0, name_col, name, max_text);
        // second line: key + hosted badge
        let key_w = ui.text_clip(tx, row.y + 36.0, FontKind::Mono, 12.0, alpha(CYAN_SOFT, 0.8 + 0.2 * sel_k), &svc.name, max_text - 50.0);
        if svc.hosted_hint && max_text > key_w + 52.0 {
            let bx = tx + key_w + 7.0;
            ui.rect_border(Rect::new(bx, row.y + 36.0, 42.0, 17.0), alpha(VIOLET, 0.25), alpha(VIOLET, 0.75), 1.0, 4.0);
            ui.text_center(bx + 21.0, row.y + 37.0, FontKind::Head, 10.5, rgb(208, 194, 255), "HOST");
        }

        // Right: state tag + chevron.
        let tag = if svc.state == STATE_RUNNING {
            "RUN"
        } else if svc.state == STATE_STOPPED {
            "STOP"
        } else if svc.state == STATE_PAUSED {
            "PAUSE"
        } else {
            "…"
        };
        ui.text_right(row.right() - 10.0, row.y + 13.0, FontKind::Mono, 10.5, alpha(col, 0.95), tag);
        if svc.state == STATE_RUNNING && svc.pid != 0 {
            ui.text_right(row.right() - 10.0, row.y + 38.0, FontKind::Mono, 10.0, alpha(TEXT_FAINT, 1.0), &format!("{}", svc.pid));
        }
        let chev = if is_sel { "›" } else { "·" };
        ui.text_right(row.right() - 9.0, row.y + 26.0, FontKind::Body, if is_sel { 16.0 } else { 12.0 }, alpha(CYAN, 0.35 + 0.55 * sel_k), chev);

        if clicked_row {
            pending = Some(svc.name.clone());
            pending_burst = Some((row.x + 4.0, dy - 10.0, 20.0, 20.0, 14));
        }
    }
    ui.pop_clip();
    v.hover_row = hover_row;

    if let Some(name) = pending {
        v.select(Some(name));
        if let Some((x, y, w, h, count)) = pending_burst {
            v.burst_at((x, y, w, h), count, 0.0, 0.8);
        }
        v.cmds.push(UiCmd::Glitch(0.35));
    }
}

// ---------------------------------------------------------------------------
// Detail area
// ---------------------------------------------------------------------------
fn draw_detail(ui: &mut Ui<'_>, v: &mut View, r: Rect) {
    let t = ui.time;
    // faint backdrop so the particles show through at reduced intensity
    ui.rect(r, alpha(rgb(6, 10, 18), 0.52), 0.0);

    if v.selected.is_none() {
        draw_empty_state(ui, v, r, t);
        return;
    }
    let Some(detail) = v.detail.clone() else {
        // Loading skeleton.
        let cx = r.cx();
        let cy = r.y + r.h * 0.42;
        let ang = (t * 0.9).fract();
        ui.add_circle_glow(cx, cy, 70.0, alpha(CYAN, 1.0), 0.25);
        ui.ring(cx, cy, 24.0, 2.5, alpha(CYAN, 0.15));
        ui.arc(cx, cy, 24.0, 3.0, ang, ang + 0.3, CYAN);
        ui.arc(cx, cy, 24.0, 3.0, ang + 0.5, ang + 0.6, MAGENTA);
        ui.text_center(cx, cy + 46.0, FontKind::Mono, 12.0, alpha(CYAN_SOFT, 0.8), "SYNCING SERVICE TELEMETRY …");
        return;
    };

    let x0 = r.x + 24.0;
    let x1 = r.right() - 24.0;
    let w = x1 - x0;
    let mut y = r.y + 16.0;

    // ---- header: back button + title + badges ----
    const BACK_W: f32 = 48.0;
    let back_r = Rect::new(x0, y - 3.0, 36.0, 36.0);
    {
        let hovered = ui.hovered(back_r);
        let hov = ui.anim("hov:detail:back", if hovered { 1.0 } else { 0.0 });
        if hov > 0.02 {
            ui.rect_border(back_r, alpha(CYAN, 0.14 * hov), alpha(CYAN, 0.6 * hov), 1.0, 8.0);
            ui.glow_box(back_r, alpha(CYAN, 0.4), 9.0, 0.28 * hov, 8.0);
        } else {
            ui.rect_border(back_r, alpha(CYAN, 0.05), alpha(CYAN, 0.28), 1.0, 8.0);
        }
        let col = mix(CYAN_SOFT, WHITE, hov * 0.6);
        let (bcx, bcy) = (back_r.cx(), back_r.cy());
        ui.line(bcx - 7.0, bcy, bcx + 7.0, bcy, 1.8, col);
        ui.line(bcx - 7.0, bcy, bcx - 1.5, bcy - 5.5, 1.8, col);
        ui.line(bcx - 7.0, bcy, bcx - 1.5, bcy + 5.5, 1.8, col);
        if hovered && ui.input.clicked {
            // Back to the home screen (clears the selection so the big deploy
            // button becomes available again).
            v.select(None);
            v.cmds.push(UiCmd::Glitch(0.3));
            v.cmds.push(UiCmd::Burst { x: bcx, y: bcy, count: 18, color: 0.0, power: 0.8, radius: 6.0 });
            return;
        }
    }
    let hx = x0 + BACK_W;
    let actions_w = 590.0f32.min(w * 0.56);
    let title_w = (w - actions_w - 12.0 - BACK_W).max(160.0);
    let name = if detail.display_name.trim().is_empty() { detail.name.as_str() } else { detail.display_name.as_str() };
    // Big-title change -> one-shot CRT pulse over the title region.
    let name_w = ui.measure(FontKind::BodyBold, 27.0, name).min(title_w);
    v.note_title(name, (hx - 10.0, y - 9.0, name_w + 34.0, 48.0), t * 2.3);
    ui.text_clip(hx, y - 2.0, FontKind::BodyBold, 27.0, rgb(240, 248, 255), name, title_w);
    // glitch reflection line under the title
    if v.glitch > 0.02 {
        ui.text(hx + v.glitch * 6.0 * (t * 40.0).sin(), y - 2.0, FontKind::BodyBold, 27.0, alpha(MAGENTA, 0.35 * v.glitch), name);
    }
    y += 41.0;
    let mut bx = hx;
    bx += ui.text(bx, y, FontKind::Mono, 13.5, alpha(CYAN_SOFT, 0.95), &detail.name) + 10.0;
    // hosted / native pill
    let (pill_txt, pill_col) = if detail.hosted { ("WSM HOSTED", VIOLET) } else { ("NATIVE", rgb(120, 140, 165)) };
    let pw = ui.measure(FontKind::Head, 10.5, pill_txt) + 14.0;
    ui.rect_border(Rect::new(bx, y + 1.0, pw, 16.0), alpha(pill_col, 0.22), alpha(pill_col, 0.8), 1.0, 4.0);
    ui.text_center(bx + pw * 0.5, y + 2.0, FontKind::Head, 10.5, mix(pill_col, WHITE, 0.45), pill_txt);
    bx += pw + 8.0;
    // startup type pill
    let st_txt = format!("{} {}", detail.start_kind.tag(), if detail.delayed_auto { "+DELAY" } else { "" });
    let sw = ui.measure(FontKind::Head, 10.5, &st_txt) + 14.0;
    ui.rect_border(Rect::new(bx, y + 1.0, sw, 16.0), alpha(CYAN, 0.1), alpha(CYAN, 0.45), 1.0, 4.0);
    ui.text_center(bx + sw * 0.5, y + 2.0, FontKind::Head, 10.5, alpha(CYAN_SOFT, 0.85), &st_txt);
    bx += sw + 8.0;
    // account pill
    let acc = if detail.account.is_empty() { "LocalSystem" } else { detail.account.as_str() };
    let aw = ui.measure(FontKind::Mono, 10.0, acc) + 14.0;
    if bx + aw < hx + title_w {
        ui.rect_border(Rect::new(bx, y + 1.0, aw, 16.0), alpha(TEXT_FAINT, 0.12), alpha(TEXT_FAINT, 0.5), 1.0, 4.0);
        ui.text(bx + 7.0, y + 2.5, FontKind::Mono, 10.0, alpha(TEXT_DIM, 0.95), acc);
    }
    y += 30.0;

    // ---- status row ----
    let sc = status_color(detail.state);
    let (status_txt, status_cn) = (status_label(detail.state), status_cn(detail.state));
    let sp_w = 8.0 + ui.measure(FontKind::Head, 13.5, status_txt) + 8.0 + ui.measure(FontKind::Body, 13.0, status_cn) + 28.0;
    let sp = Rect::new(hx, y, sp_w, 28.0);
    ui.rect_border(sp, alpha(sc, 0.16), alpha(sc, 0.65), 1.0, 14.0);
    if detail.state == STATE_RUNNING {
        let pulse = 0.6 + 0.4 * (t * 3.0).sin();
        ui.add_circle_glow(sp.x + 15.0, sp.cy(), 11.0, alpha(sc, 1.0), 0.5 * pulse);
        ui.circle(sp.x + 15.0, sp.cy(), 3.6, sc);
    } else if detail.state == STATE_RUNNING - 2 || detail.state == STATE_PAUSED {
        ui.circle(sp.x + 15.0, sp.cy(), 3.4, sc);
    } else {
        ui.ring(sp.x + 15.0, sp.cy(), 4.2, 1.8, alpha(sc, 0.9));
    }
    let tx = sp.x + 25.0;
    let tw = ui.text(tx, vcenter_y(sp.cy(), FontKind::Head, 13.5), FontKind::Head, 13.5, mix(sc, WHITE, 0.25), status_txt);
    ui.text(tx + tw + 8.0, vcenter_y(sp.cy(), FontKind::Body, 13.0), FontKind::Body, 13.0, alpha(TEXT_DIM, 0.95), status_cn);
    y += 36.0;

    // meta chips: PID / uptime / restarts / backoff retry / exit
    let mut mx = hx;
    let runtime = detail.runtime.as_ref();
    let pid_val = if detail.hosted {
        runtime.map(|r| r.app_pid).unwrap_or(0)
    } else {
        detail.pid
    };
    let pid_txt = if pid_val != 0 { format!("PID {}", pid_val) } else { "PID —".into() };
    mx += chip(ui, mx, y, &pid_txt, TEXT_DIM, 0) + 8.0;
    let up = if detail.state == STATE_RUNNING {
        match runtime {
            Some(rt) if rt.app_started_unix_ms > 0 => fmt_uptime(rt.app_started_unix_ms),
            _ => fmt_uptime(runtime.map(|r| r.host_started_unix_ms).unwrap_or(0)),
        }
    } else {
        "—".into()
    };
    mx += chip(ui, mx, y, &format!("UPTIME {up}"), CYAN_SOFT, 1) + 8.0;
    if let Some(rt) = runtime {
        if detail.hosted {
            mx += chip(ui, mx, y, &format!("RESTARTS {}", rt.restarts), if rt.restarts > 0 { AMBER } else { TEXT_DIM }, 2) + 8.0;
            if rt.action == "restarting" {
                let txt = match rt.next_restart_ms {
                    Some(ms) if ms > 0 => format!("NEXT RETRY {:.1}s", ms as f32 / 1000.0),
                    _ => "RETRYING".to_string(),
                };
                mx += chip(ui, mx, y, &txt, AMBER, 4) + 8.0;
            }
            if let Some(code) = rt.last_exit_code {
                let col = if code == 0 { GREEN } else { RED };
                chip(ui, mx, y, &format!("LAST EXIT {code}"), col, 3);
            }
        }
    } else if detail.state == STATE_STOPPED && !detail.hosted && detail.exit_code != 0 {
        chip(ui, mx, y, &format!("EXIT {}", detail.exit_code), RED, 3);
    }

    // ---- action buttons (right side of header) ----
    let btn_y = r.y + 22.0;
    let btn_h = 44.0;
    let mut bx = x1;
    let state = detail.state;
    let pending = matches!(state, STATE_START_PENDING | STATE_STOP_PENDING | STATE_CONTINUE_PENDING | STATE_PAUSE_PENDING);
    let mut clicked: Option<ActionKind> = None;
    let mut open_confirm: Option<ConfirmDraft> = None;

    if detail.hosted {
        bx -= 100.0;
        let rr = Rect::new(bx, btn_y, 100.0, btn_h);
        if ui.button("act:uninstall", rr, "卸载", "REMOVE", BtnKind::Danger, !pending) {
            open_confirm = Some(ConfirmDraft {
                title: "卸载宿主服务".into(),
                message: format!("确认停止并删除服务 {} ？", detail.name),
                detail: "将删除 Windows 服务注册、WSM 宿主配置与运行时状态；日志文件可选保留。".into(),
                confirm_label: "确认卸载".into(),
                danger: true,
                action: ConfirmAction::Uninstall { name: detail.name.clone(), purge_logs: false },
                busy: false,
                error: None,
            });
        }
        bx -= 8.0;
    }
    // Restart
    bx -= 104.0;
    if ui.button("act:restart", Rect::new(bx, btn_y, 104.0, btn_h), "重启", "RESTART", BtnKind::Ghost, !pending) {
        clicked = Some(if state == STATE_STOPPED { ActionKind::Start } else { ActionKind::Restart });
        v.last_burst = (bx, btn_y, 104.0, btn_h);
    }
    bx -= 8.0;
    // Pause / Continue
    let can_pause = state == STATE_RUNNING && (detail.controls_accepted & ACCEPT_PAUSE_CONTINUE) != 0;
    let can_continue = state == STATE_PAUSED;
    bx -= 100.0;
    if can_continue {
        if ui.button("act:continue", Rect::new(bx, btn_y, 100.0, btn_h), "继续", "RESUME", BtnKind::Ghost, true) {
            clicked = Some(ActionKind::Continue);
            v.last_burst = (bx, btn_y, 100.0, btn_h);
        }
    } else if ui.button("act:pause", Rect::new(bx, btn_y, 100.0, btn_h), "暂停", "PAUSE", BtnKind::Ghost, can_pause && !pending) {
        clicked = Some(ActionKind::Pause);
        v.last_burst = (bx, btn_y, 100.0, btn_h);
    }
    bx -= 8.0;
    // Stop
    let can_stop = matches!(state, STATE_RUNNING | STATE_PAUSED) || (state == STATE_START_PENDING);
    bx -= 104.0;
    if ui.button("act:stop", Rect::new(bx, btn_y, 104.0, btn_h), "停止", "STOP", BtnKind::Danger, can_stop && !matches!(state, STATE_STOP_PENDING | STATE_STOPPED)) {
        v.modal = Some(Modal::Confirm(ConfirmDraft {
            title: "停止服务".into(),
            message: format!("确认停止服务 {} ？", detail.name),
            detail: if detail.hosted {
                "宿主将按已配置的停止序列（控制台信号 / 窗口关闭 / 线程退出 / 强制终止）结束后台进程。".into()
            } else {
                "将向 Windows 服务控制管理器发送停止请求。".into()
            },
            confirm_label: "停止服务".into(),
            danger: false,
            action: ConfirmAction::Stop { name: detail.name.clone() },
            busy: false,
            error: None,
        }));
    }
    bx -= 8.0;
    // Start
    bx -= 112.0;
    if ui.button("act:start", Rect::new(bx, btn_y, 112.0, btn_h), "启动", "START", BtnKind::Primary, state == STATE_STOPPED && !pending) {
        clicked = Some(ActionKind::Start);
        v.last_burst = (bx, btn_y, 112.0, btn_h);
    }
    if let Some(a) = clicked {
        let action = match a {
            ActionKind::Start => BackendAction::Start(detail.name.clone()),
            ActionKind::Restart => BackendAction::Restart(detail.name.clone()),
            ActionKind::Pause => BackendAction::Pause(detail.name.clone()),
            ActionKind::Continue => BackendAction::Continue(detail.name.clone()),
            _ => BackendAction::Start(detail.name.clone()),
        };
        v.cmds.push(UiCmd::Action(action));
        v.cmds.push(UiCmd::Glitch(0.55));
        let lb = v.last_burst;
        v.burst_at(lb, 46, 0.0, 1.1);
    }
    if let Some(c) = open_confirm {
        v.modal = Some(Modal::Confirm(c));
    }

    // Divider + tabs.
    let tabs_y = r.y + 160.0;
    ui.rect(Rect::new(x0, tabs_y, w, 1.0), alpha(CYAN, 0.14), 0.0);
    let tab_labels = [("概览", "OVERVIEW"), ("运行配置", "CONFIG"), ("日志", "LOGS")];
    let tab_w = 168.0;
    for (i, (cn, en)) in tab_labels.iter().enumerate() {
        let tr = Rect::new(x0 + i as f32 * tab_w, tabs_y, tab_w, TABBAR_H);
        let hovered = ui.hovered(tr);
        let hov = ui.anim(&format!("tab:{i}"), if hovered { 1.0 } else { 0.0 });
        let active = (v.tab as f32 - i as f32).abs() < 0.5;
        let active_k = ui.anim(&format!("tabsel:{i}"), if active { 1.0 } else { 0.0 });
        let press = ui.anim(&format!("tabpress:{i}"), if hovered && ui.input.mouse_down { 1.0 } else { 0.0 });
        let clicked_tab = hovered && ui.input.clicked && v.tab != i;
        let fx = ui.pulse_key(&format!("tabclick:{i}"), clicked_tab, 0.30);
        let lift = hov * 0.6 - press * 0.9;
        let trr = tr.inset(-lift, -lift * 0.4);
        if active_k > 0.01 {
            let p = 0.5 + 0.5 * (ui.time * 3.2 + i as f32).sin();
            ui.rect(trr.inset(2.0, 5.0), alpha(CYAN, 0.045 * active_k), 5.0);
            ui.glow_box(trr.inset(10.0, 9.0), alpha(CYAN, 0.35), 10.0, (0.07 + 0.035 * p) * active_k, 6.0);
        }
        let col = mix(mix(TEXT_DIM, TEXT, hov), mix(CYAN_SOFT, WHITE, 0.3), active_k);
        let ty = trr.cy() - 15.0 * FontKind::BodyBold.line_h() * 0.5 - 1.0 - press * 0.5;
        let cw = ui.text(trr.x + 18.0, ty, FontKind::BodyBold, 15.0, col, cn);
        ui.text(trr.x + 18.0 + cw + 8.0, ty + 4.5, FontKind::Head, 10.5, alpha(mix(TEXT_FAINT, CYAN, active_k), 0.8 + 0.2 * hov), en);
        if fx > 0.001 {
            let p = 1.0 - fx;
            let (mx, my) = ui.input.press_pos;
            let cx = mx.clamp(trr.x + 12.0, trr.right() - 12.0);
            let cy = my.clamp(trr.y + 10.0, trr.bottom() - 10.0);
            ui.push_clip(trr);
            ui.ring(cx, cy, 5.0 + 42.0 * p, 1.7, alpha(CYAN, 0.5 * fx));
            ui.add_circle_glow(cx, cy, 14.0 + 20.0 * p, alpha(CYAN, 1.0), 0.16 * fx);
            ui.pop_clip();
        }
        if clicked_tab {
            v.tab = i;
            v.cmds.push(UiCmd::Glitch(0.25));
        }
    }
    // Sliding underline with a gentle travelling glow.
    let ux = x0 + v.tab_anim * tab_w + 16.0;
    let upulse = 0.5 + 0.5 * (t * 3.4).sin();
    ui.rect(Rect::new(ux, tabs_y + TABBAR_H - 3.0, tab_w - 32.0, 3.0), alpha(CYAN, 0.95), 1.5);
    ui.glow_box(Rect::new(ux, tabs_y + TABBAR_H - 3.0, tab_w - 32.0, 3.0), alpha(CYAN, 0.7), 10.0 + 2.0 * upulse, 0.45 + 0.2 * upulse, 1.5);
    // Right hint on the tab bar.
    let hint = match v.tab {
        0 => "LIVE TELEMETRY",
        1 => "RESTART REQUIRED TO APPLY",
        _ => "STDOUT / STDERR STREAMS",
    };
    ui.text_right(x1 - 4.0, tabs_y + 14.0, FontKind::Mono, 10.5, alpha(TEXT_FAINT, 0.9), hint);

    let content = Rect::new(x0, tabs_y + TABBAR_H + 10.0, w, (r.bottom() - tabs_y - TABBAR_H - 18.0).max(80.0));
    match v.tab {
        0 => draw_overview(ui, v, content, &detail),
        1 => crate::screens_form::draw_config(ui, v, content, &detail),
        _ => draw_logs(ui, v, content, &detail),
    }
}

fn chip(ui: &mut Ui<'_>, x: f32, y: f32, text: &str, col: C, _idx: usize) -> f32 {
    let tw = ui.measure(FontKind::Mono, 11.0, text);
    let w = tw + 20.0;
    let r = Rect::new(x, y, w, 24.0);
    ui.rect_border(r, alpha(col, 0.08), alpha(col, 0.32), 1.0, 4.0);
    ui.text(x + 10.0, vcenter_y(y + 12.0, FontKind::Mono, 11.0), FontKind::Mono, 11.0, alpha(col, 0.95), text);
    w
}

fn draw_empty_state(ui: &mut Ui<'_>, v: &mut View, r: Rect, t: f32) {
    let cx = r.cx();
    let cy = r.y + r.h * 0.36;
    // Big rotating radar rings.
    ui.blob(Rect::new(cx - 150.0, cy - 150.0, 300.0, 300.0), alpha(CYAN, 1.0), 0.22);
    ui.ring(cx, cy, 86.0, 1.5, alpha(CYAN, 0.22));
    ui.ring(cx, cy, 62.0, 1.2, alpha(CYAN, 0.16));
    let a = (t * 0.35).fract();
    ui.arc(cx, cy, 86.0, 2.4, a, a + 0.16, alpha(CYAN, 0.9));
    ui.arc(cx, cy, 62.0, 2.0, 1.0 - a, 1.16 - a, alpha(MAGENTA, 0.8));
    ui.line_rot(cx, cy, 18.0, 3.0, 0.7853982, alpha(CYAN, 0.95));
    ui.line_rot(cx, cy, 18.0, 3.0, -0.7853982, alpha(MAGENTA, 0.9));
    ui.circle(cx, cy, 3.0, WHITE);

    let title = "AWAITING TARGET";
    let title_w = ui.measure(FontKind::Brand, 27.0, title);
    // Big-title reveal -> one-shot CRT pulse over the title region.
    v.note_title("empty", (cx - title_w * 0.5 - 16.0, cy + 104.0, title_w + 32.0, 46.0), t * 3.1);
    ui.text_center(cx, cy + 112.0, FontKind::Brand, 27.0, rgb(226, 244, 255), title);
    // glitch copies
    let g = ((t * 1.7).sin() * 0.5 + 0.5).powi(8) * 0.6;
    if g > 0.05 {
        ui.text_center(cx + 4.0 * g, cy + 112.0, FontKind::Brand, 27.0, alpha(CYAN, 0.4 * g), "AWAITING TARGET");
        ui.text_center(cx - 4.0 * g, cy + 112.0, FontKind::Brand, 27.0, alpha(MAGENTA, 0.4 * g), "AWAITING TARGET");
    }
    ui.text_center(cx, cy + 152.0, FontKind::Body, 14.5, TEXT_DIM, "从左侧选择一个服务，或部署一个新的宿主服务");
    let bw = 220.0;
    let br = Rect::new(cx - bw * 0.5, cy + 190.0, bw, 48.0);
    if ui.button("empty:install", br, "＋ 部署新服务", "DEPLOY HOSTED SERVICE", BtnKind::Primary, true) {
        v.modal = Some(Modal::Install(InstallDraft::new()));
        v.cmds.push(UiCmd::Glitch(0.5));
    }
    ui.text_center(cx, cy + 252.0, FontKind::Mono, 11.0, alpha(CYAN, 0.45), "TIP :: CTRL+F 搜索服务 · F5 刷新 · ↑↓ 切换目标");
}

// ---------------------------------------------------------------------------
// Overview tab
// ---------------------------------------------------------------------------
fn draw_overview(ui: &mut Ui<'_>, v: &mut View, viewport: Rect, detail: &ServiceDetail) {
    let tab = 0usize;
    ui.scroll_begin("ov", viewport, v.content_h[tab], &mut v.content_scroll[tab]);
    ui.push_clip(Rect::new(viewport.x, viewport.y, viewport.w - 2.0, viewport.h));
    let off = v.content_scroll[tab];
    let x = viewport.x;
    let w = viewport.w - 14.0;
    let mut y = viewport.y + 4.0 - off;

    // ---- stat cards ----
    let gap = 12.0;
    let card_w = (w - 3.0 * gap) / 4.0;
    let card_h = 88.0;
    let rt = detail.runtime.as_ref();
    let hosted = detail.hosted;
    let uptime = if detail.state == STATE_RUNNING {
        match rt {
            Some(r) if r.app_started_unix_ms > 0 => fmt_uptime(r.app_started_unix_ms),
            _ => fmt_uptime(rt.map(|r| r.host_started_unix_ms).unwrap_or(0)),
        }
    } else {
        "—".into()
    };
    let restarts = rt.filter(|_| hosted).map(|r| r.restarts).unwrap_or(0);
    let last_exit = rt.and_then(|r| r.last_exit_code);
    let stats = detail.proc_stats.as_ref();
    let cards: [(&str, &str, String, C, FontKind); 4] = [
        ("UPTIME", "运行时长", uptime, CYAN, FontKind::Brand),
        ("RESTARTS", "自动重启", if hosted { restarts.to_string() } else { "—".into() }, if restarts > 0 { AMBER } else { VIOLET }, FontKind::Head),
        ("LAST EXIT", "上次退出码", match (hosted, last_exit) { (true, Some(c)) => format!("{c:03}"), (true, None) => "—".into(), _ => if detail.state == STATE_STOPPED && detail.exit_code != 0 { format!("{:03}", detail.exit_code) } else { "—".into() } }, if last_exit.map(|c| c != 0).unwrap_or(false) { RED } else { GREEN }, FontKind::Head),
        ("CPU / MEM", "进程占用", match stats { Some(s) => format!("{:.0}% · {:.0}M", s.cpu_pct, s.mem_mb), None => "—".into() }, MAGENTA, FontKind::Head),
    ];
    for (i, (tag, cn, val, col, fk)) in cards.iter().enumerate() {
        let r = Rect::new(x + i as f32 * (card_w + gap), y, card_w, card_h);
        let hovered = ui.hovered(r);
        let hov = ui.anim(&format!("stat:{i}"), if hovered { 1.0 } else { 0.0 });
        ui.rect(r, alpha(rgb(14, 25, 42), 0.9), 8.0);
        ui.rect_border(r, [0.0; 4], alpha(*col, 0.22 + 0.35 * hov), 1.0, 8.0);
        if hov > 0.02 {
            ui.glow_box(r, alpha(*col, 0.4), 14.0, 0.22 * hov, 8.0);
        }
        ui.rect(Rect::new(r.x + 12.0, r.y + 1.0, 34.0, 2.0), alpha(*col, 0.85), 1.0);
        ui.text(r.x + 14.0, r.y + 12.0, FontKind::Mono, 10.5, alpha(TEXT_FAINT, 1.0), tag);
        let tw = ui.measure(FontKind::Mono, 10.5, tag);
        ui.text(r.x + 14.0 + tw + 7.0, r.y + 12.0, FontKind::Body, 13.5, alpha(TEXT_DIM, 0.9), cn);
        ui.text_clip(r.x + 14.0, r.y + 35.0, *fk, 24.0, mix(*col, WHITE, 0.25), val, r.w - 24.0);
        // tiny decorative bar
        ui.rect(Rect::new(r.right() - 30.0, r.bottom() - 12.0, 18.0, 2.0), alpha(*col, 0.35), 1.0);
        ui.rect(Rect::new(r.right() - 24.0, r.bottom() - 8.0, 12.0, 2.0), alpha(*col, 0.2), 1.0);
    }
    y += card_h + 16.0;

    // ---- two columns ----
    let left_w = ((w - 14.0) * 0.56).floor();
    let right_w = w - 14.0 - left_w;
    let col_gap = 14.0;
    let lx = x;
    let rx = x + left_w + col_gap;

    // Left: identity card (height estimated from the row content, then drawn)
    let identity_top = y;
    let rows: Vec<(&str, String, FontKind, C)> = vec![
        ("可执行路径", detail.binary_path.clone(), FontKind::Mono, TEXT),
        ("启动类型", format!("{}{}", detail.start_kind.label(), if detail.delayed_auto { "（延迟自动）" } else { "" }), FontKind::Body, TEXT),
        ("运行账户", if detail.account.is_empty() { "LocalSystem".into() } else { detail.account.clone() }, FontKind::Body, TEXT),
        ("服务依赖", if detail.dependencies.is_empty() { "无".into() } else { detail.dependencies.join(", ") }, FontKind::Body, TEXT),
        ("描述", if detail.description.trim().is_empty() { "（未设置）".into() } else { detail.description.clone() }, FontKind::Body, TEXT_DIM),
    ];
    let mut est_h = 16.0 + 38.0;
    for (i, (_, val, _, _)) in rows.iter().enumerate() {
        if i == 0 || i == 4 {
            let lines = (val.chars().count() / 42 + 1).min(if i == 0 { 2 } else { 3 }) as f32;
            est_h += lines * 19.5 + 9.0;
        } else {
            est_h += 26.0;
        }
    }
    let card = Rect::new(lx, identity_top, left_w, est_h);
    ui.panel(card, CYAN);
    let mut cy = card.y + 14.0;
    let ix = card.x + 16.0;
    let iw = card.w - 32.0;
    ui.section_title(ix, cy, CYAN, "服务身份", "IDENTITY");
    cy += 32.0;
    for (i, (label, val, fk, fc)) in rows.iter().enumerate() {
        let lw = 92.0;
        ui.text(ix, cy + 1.0, FontKind::Body, 13.0, alpha(TEXT_FAINT, 1.0), label);
        let vx = ix + lw;
        let vw = iw - lw - if i == 0 { 58.0 } else { 0.0 };
        if i == 0 {
            let h = ui.text_wrap(vx, cy, *fk, 12.0, *fc, val, vw, 2);
            let br = Rect::new(ix + iw - 52.0, cy - 2.0, 52.0, 24.0);
            if ui.button("id:copy", br, "复制", "", BtnKind::Subtle, true) {
                v.cmds.push(UiCmd::Copy(val.clone()));
                v.cmds.push(UiCmd::Toast(ToastKind::Info, "路径已复制到剪贴板".into()));
            }
            cy += h.max(24.0) + 9.0;
        } else if i == 4 {
            let h = ui.text_wrap(vx, cy, *fk, 12.0, *fc, val, vw, 3);
            cy += h.max(21.0);
        } else {
            ui.text_clip(vx, cy, *fk, if *fk == FontKind::Mono { 12.0 } else { 13.5 }, *fc, val, vw);
            cy += 26.0;
        }
    }
    let left_bottom = card.bottom();

    // Right column: telemetry card (+ optional runtime summary / log preview stacked)
    let cards_gap = 14.0;
    let mut ry = y;
    // Telemetry card
    let tele_h = 218.0;
    let tr = Rect::new(rx, ry, right_w, tele_h);
    ui.panel(tr, MAGENTA);
    let tx = tr.x + 16.0;
    let tw = tr.w - 32.0;
    let mut ty = tr.y + 14.0;
    ui.section_title(tx, ty, MAGENTA, "运行时遥测", "TELEMETRY");
    ty += 32.0;
    if hosted {
        if let Some(rt) = rt {
            let items = [
                ("HOST PID", format!("{}", rt.host_pid)),
                ("APP PID", format!("{}", rt.app_pid)),
                ("ACTION", rt.action.to_uppercase()),
                ("LAST EXIT", format!("{} {}", rt.last_exit_code.map(|c| c.to_string()).unwrap_or_else(|| "—".into()), fmt_unix_ms(rt.last_exit_unix_ms))),
            ];
            let cw = (tw - 8.0) / 4.0;
            for (i, (k, val)) in items.iter().enumerate() {
                let cx = tx + i as f32 * (cw + 2.6);
                ui.text(cx, ty, FontKind::Mono, 10.0, alpha(TEXT_FAINT, 1.0), k);
                ui.text_clip(cx, ty + 13.0, FontKind::Head, 14.0, if i == 2 { CYAN_SOFT } else { TEXT }, val, cw - 4.0);
            }
        } else {
            ui.text(tx, ty, FontKind::Body, 13.0, alpha(TEXT_DIM, 0.9), "等待宿主上报状态文件…");
        }
        ty += 46.0;
    } else if let Some(ps) = stats {
        ui.text(tx, ty, FontKind::Mono, 12.0, alpha(TEXT_DIM, 0.95), &format!("PID {} · CPU {:.1}% · MEM {:.1} MB (single core %)", detail.pid, ps.cpu_pct, ps.mem_mb));
        ty += 28.0;
    } else {
        ui.text(tx, ty, FontKind::Body, 13.0, alpha(TEXT_DIM, 0.9), "原生服务无 WSM 宿主运行时数据");
        ty += 28.0;
    }
    // CPU sparkline
    let cpu_vals: Vec<f32> = v.cpu_hist.iter().copied().collect();
    let sw = (tw - 12.0) * 0.5;
    let cpu_cur = cpu_vals.last().copied().unwrap_or(0.0);
    let mem_cur = v.mem_hist.back().copied().unwrap_or(0.0);
    ui.text(tx, ty, FontKind::Mono, 10.5, alpha(CYAN_SOFT, 0.85), &format!("CPU {:>5.1}%", cpu_cur));
    ui.text(tx + sw + 12.0, ty, FontKind::Mono, 10.5, alpha(VIOLET, 0.95), &format!("MEM {:>6.1} MB", mem_cur));
    ty += 17.0;
    ui.sparkline(Rect::new(tx, ty, sw, 60.0), &cpu_vals, 100.0, CYAN);
    let mem_vals: Vec<f32> = v.mem_hist.iter().copied().collect();
    let mem_max = mem_vals.iter().cloned().fold(0.0f32, f32::max).max(16.0) * 1.25;
    ui.sparkline(Rect::new(tx + sw + 12.0, ty, sw, 60.0), &mem_vals, mem_max, VIOLET);
    ry += tele_h + cards_gap;

    // Runtime config snapshot card (hosted only)
    if hosted {
        if let Some(cfg) = &detail.config {
            let stop_chips = [
                ("CONSOLE", cfg.stop_console),
                ("WINDOW", cfg.stop_window),
                ("THREAD", cfg.stop_thread),
                ("KILL", cfg.stop_terminate),
            ];
            let snap_h = 204.0;
            let sr = Rect::new(rx, ry, right_w, snap_h);
            ui.panel(sr, VIOLET);
            let sx = sr.x + 16.0;
            let sw2 = sr.w - 32.0;
            let mut sy = sr.y + 14.0;
            ui.section_title(sx, sy, VIOLET, "运行配置摘要", "SNAPSHOT");
            let edit_r = Rect::new(sr.right() - 16.0 - 96.0, sy - 4.0, 96.0, 26.0);
            if ui.button("snap:edit", edit_r, "编辑配置", "", BtnKind::Ghost, true) {
                v.tab = 1;
            }
            sy += 32.0;
            let lw = 86.0;
            ui.text(sx, sy + 1.0, FontKind::Body, 13.0, alpha(TEXT_FAINT, 1.0), "程序与参数");
            let prog = if cfg.app_args.trim().is_empty() { cfg.app_path.clone() } else { format!("{} {}", cfg.app_path, cfg.app_args) };
            ui.text_clip(sx + lw, sy, FontKind::Mono, 12.0, TEXT, &prog, sw2 - lw);
            sy += 26.0;
            ui.text(sx, sy + 1.0, FontKind::Body, 13.0, alpha(TEXT_FAINT, 1.0), "工作目录");
            let dir_txt = if cfg.app_dir.trim().is_empty() { "（与程序相同）".to_string() } else { cfg.app_dir.clone() };
            ui.text_clip(sx + lw, sy, FontKind::Mono, 12.0, TEXT, &dir_txt, sw2 - lw);
            sy += 26.0;
            ui.text(sx, sy + 1.0, FontKind::Body, 13.0, alpha(TEXT_FAINT, 1.0), "退出策略");
            let exit_txt = if cfg.backoff {
                format!(
                    "{} · 节流 {}ms · 初始 {}ms · 退避 ×{} ≤ {}ms",
                    cfg.exit_default.tag(),
                    cfg.throttle_ms,
                    cfg.restart_delay_ms,
                    cfg.backoff_factor,
                    cfg.backoff_max_ms
                )
            } else {
                format!(
                    "{} · 节流 {}ms · 重启延迟 {}ms · 退避 OFF",
                    cfg.exit_default.tag(),
                    cfg.throttle_ms,
                    cfg.restart_delay_ms
                )
            };
            ui.text_clip(sx + lw, sy, FontKind::Mono, 12.0, if cfg.exit_default == ExitAction::Restart { CYAN_SOFT } else { AMBER }, &exit_txt, sw2 - lw);
            sy += 26.0;
            ui.text(sx, sy + 3.0, FontKind::Body, 13.0, alpha(TEXT_FAINT, 1.0), "停止序列");
            let mut cx = sx + lw;
            for (tag, on) in stop_chips {
                let tw = ui.measure(FontKind::Head, 10.5, tag) + 14.0;
                let col = if on { GREEN } else { TEXT_FAINT };
                ui.rect_border(Rect::new(cx, sy, tw, 17.0), alpha(col, 0.12), alpha(col, if on { 0.7 } else { 0.35 }), 1.0, 4.0);
                ui.text_center(cx + tw * 0.5, sy + 2.0, FontKind::Head, 10.5, alpha(col, 0.95), tag);
                cx += tw + 6.0;
            }
            sy += 26.0;
            ui.text(sx, sy + 1.0, FontKind::Body, 13.0, alpha(TEXT_FAINT, 1.0), "日志重定向");
            let log_txt = format!(
                "{} · {}",
                if cfg.rotate { format!("轮转 {:.1}MB × {}", cfg.rotate_bytes as f64 / 1048576.0, cfg.rotate_keep) } else { "不轮转".into() },
                cfg.stdout_path
            );
            ui.text_clip(sx + lw, sy, FontKind::Mono, 12.0, TEXT_DIM, &log_txt, sw2 - lw);
            ry += snap_h + cards_gap;

            // Log tail card
            let tail_h = 204.0;
            let lr = Rect::new(rx, ry, right_w, tail_h);
            ui.panel(lr, CYAN);
            let lx2 = lr.x + 16.0;
            let mut ly = lr.y + 14.0;
            ui.section_title(lx2, ly, CYAN, "日志尾部", "LIVE TAIL");
            let more_r = Rect::new(lr.right() - 16.0 - 96.0, ly - 4.0, 96.0, 26.0);
            if ui.button("snap:logs", more_r, "查看日志", "", BtnKind::Ghost, true) {
                v.tab = 2;
            }
            ly += 32.0;
            let tail_lines: Vec<&String> = v.log_out.iter().rev().take(7).collect::<Vec<_>>().into_iter().rev().collect();
            if tail_lines.is_empty() {
                ui.text(lx2, ly + 10.0, FontKind::Mono, 12.0, alpha(TEXT_FAINT, 0.9), "NO OUTPUT YET // 等待进程写入 stdout …");
            } else {
                for line in tail_lines {
                    ui.text_clip(lx2, ly, FontKind::Mono, 12.0, log_line_color(line), line, lr.w - 32.0);
                    ly += 19.5;
                }
            }
            ry += tail_h + cards_gap;
        }
    } else {
        // Native service info card
        let nr = Rect::new(rx, ry, right_w, 142.0);
        ui.panel(nr, VIOLET);
        let nx = nr.x + 16.0;
        let mut ny = nr.y + 14.0;
        ui.section_title(nx, ny, VIOLET, "原生服务提示", "NATIVE");
        ny += 32.0;
        ui.text_wrap(nx, ny, FontKind::Body, 13.5, TEXT_DIM, "WSM 可以启停、编辑原生服务的基础属性（显示名、描述、启动类型、账户、依赖）。若要获得日志重定向、崩溃自动重启、退出节流等宿主能力，请将程序重新部署为 WSM 宿主服务。", nr.w - 32.0, 3);
        ry += 142.0 + cards_gap;
    }

    let content_bottom = ry.max(left_bottom);
    let real_h = (content_bottom - (viewport.y + 4.0 - off)) + 16.0;
    v.content_h[tab] = real_h;
    v.scroll_tab = tab;
    let max_off = (real_h - viewport.h).max(0.0);
    v.content_scroll[tab] = v.content_scroll[tab].clamp(0.0, max_off);
    ui.pop_clip();
}

pub fn log_line_color(line: &str) -> C {
    let l = line.to_lowercase();
    if l.contains("error") || l.contains("panic") || l.contains("fatal") || l.contains("fail") || l.contains("crash") || l.contains("错误") || l.contains("失败") {
        rgb(255, 120, 140)
    } else if l.contains("warn") || l.contains("警告") {
        rgb(255, 200, 110)
    } else if l.contains("spawned") || l.contains("stopped") || l.contains("starting") || l.contains("ctrl+c") {
        alpha(CYAN_SOFT, 0.92)
    } else {
        rgb(186, 206, 228)
    }
}

// ---------------------------------------------------------------------------
// Logs tab
// ---------------------------------------------------------------------------
fn draw_logs(ui: &mut Ui<'_>, v: &mut View, viewport: Rect, detail: &ServiceDetail) {
    let x = viewport.x;
    let w = viewport.w - 14.0;
    let mut y = viewport.y + 4.0;
    if !detail.hosted {
        let r = Rect::new(x, y, w, 140.0);
        ui.panel(r, CYAN);
        ui.section_title(r.x + 16.0, r.y + 16.0, CYAN, "无日志流", "NO STREAM");
        ui.text_wrap(r.x + 16.0, r.y + 54.0, FontKind::Body, 13.0, TEXT_DIM, "原生服务的输出不会经过 WSM。部署为宿主服务后，stdout / stderr 会被重定向并轮转到 ProgramData\\WSM\\logs\\<服务名>\\，可在这里实时查看。", r.w - 32.0, 3);
        return;
    }
    // ---- toolbar ----
    let segs = [("STDOUT", 0u8), ("STDERR", 1), ("合并", 2), ("宿主日志", 3)];
    let mut sx = x;
    let stream_before = v.log_stream;
    for (label, val) in segs {
        let tw = ui.measure(FontKind::Body, 13.0, label);
        let sw = tw + 27.0;
        let r = Rect::new(sx, y, sw, 34.0);
        let selected = v.log_stream == val;
        let hovered = ui.hovered(r);
        let hov = ui.anim(&format!("logseg:{val}"), if hovered { 1.0 } else { 0.0 });
        if selected {
            ui.rect_grad_border(r, alpha(CYAN, 0.24), alpha(VIOLET, 0.14), alpha(CYAN, 0.9), 1.0, 5.0);
        } else {
            ui.rect_border(r, alpha(CYAN, 0.04 + 0.06 * hov), alpha(CYAN, 0.2 + 0.3 * hov), 1.0, 5.0);
        }
        ui.text_center(r.cx(), vcenter_y(r.cy(), FontKind::Body, 13.0), if selected { FontKind::BodyBold } else { FontKind::Body }, 12.0, if selected { mix(CYAN_SOFT, WHITE, 0.3) } else { mix(TEXT_DIM, TEXT, hov) }, label);
        if hovered && ui.input.clicked && !selected {
            v.log_stream = val;
            v.log_scroll = 0.0;
        }
        sx += sw + 6.0;
    }
    if v.log_stream != stream_before {
        v.log_scroll = 0.0;
        v.cmds.push(UiCmd::Glitch(0.2));
    }
    // auto scroll checkbox
    let auto_x = sx + 12.0;
    if auto_x + 110.0 < x + w - 330.0 {
        ui.checkbox("log:auto", auto_x, y + 17.0, &mut v.log_autoscroll, "自动滚动");
    }
    // right: search + open folder
    let folder_r = Rect::new(x + w - 130.0, y, 130.0, 34.0);
    if ui.button("log:folder", folder_r, "打开日志目录", "", BtnKind::Ghost, true) {
        let dir = wsm_core::registry::log_dir(&detail.name);
        v.cmds.push(UiCmd::OpenFolder(dir.to_string_lossy().into_owned()));
    }
    let search_w = 230.0;
    let search_r = Rect::new(folder_r.x - 8.0 - search_w, y, search_w, 34.0);
    if search_r.x > sx + 140.0 {
        if ui.text_input("log.search", &mut v.log_search, search_r, InputOpts { placeholder: "过滤关键字…", ..Default::default() }) {
            v.log_scroll = 0.0;
        }
    }
    y += 44.0;

    // ---- stream data ----
    let stream_lines: Vec<&String> = match v.log_stream {
        0 => v.log_out.iter().collect(),
        1 => v.log_err.iter().collect(),
        2 => {
            let mut merged: Vec<&String> = v.log_out.iter().chain(v.log_err.iter()).collect();
            merged.sort_by(|a, b| line_key(a.as_str()).cmp(&line_key(b.as_str())));
            merged
        }
        _ => v.log_host.iter().collect(),
    };
    let q = v.log_search.trim().to_lowercase();
    let lines: Vec<&String> = stream_lines
        .into_iter()
        .filter(|l| q.is_empty() || l.to_lowercase().contains(&q))
        .collect();

    let view = Rect::new(x, y, w, (viewport.bottom() - y - 18.0).max(60.0));
    ui.rect(view, alpha(rgb(3, 7, 13), 0.9), 8.0);
    ui.rect_border(view, [0.0; 4], alpha(CYAN, 0.22), 1.0, 8.0);
    // subtle top glow line
    ui.glow_box(Rect::new(view.x + 20.0, view.y, view.w - 40.0, 1.0), alpha(CYAN, 0.4), 6.0, 0.25, 0.5);

    let line_h = 21.0;
    let pad_top = 10.0;
    let total_h = lines.len() as f32 * line_h + pad_top * 2.0;
    v.log_h = total_h;
    if v.log_autoscroll {
        v.log_scroll = (total_h - view.h).max(0.0);
    }
    let inner = Rect::new(view.x + 4.0, view.y + 2.0, view.w - 8.0, view.h - 4.0);
    ui.scroll_begin("logs", inner, total_h, &mut v.log_scroll);
    let off = v.log_scroll;
    ui.push_clip(inner);
    if lines.is_empty() {
        let msg = if q.is_empty() { "NO LOG DATA // 等待进程输出 …" } else { "没有匹配的日志行" };
        ui.text_center(inner.cx(), inner.y + inner.h * 0.42, FontKind::Mono, 12.0, alpha(TEXT_FAINT, 0.95), msg);
    } else {
        let first = ((off - pad_top) / line_h).floor().max(0.0) as usize;
        let count = (view.h / line_h).ceil() as usize + 2;
        let last = (first + count).min(lines.len());
        for i in first..last {
            let ly = inner.y + pad_top + i as f32 * line_h - off;
            let line = lines[i];
            let mut col = log_line_color(line);
            if !q.is_empty() {
                col = mix(col, ACID, 0.6);
            }
            // line number gutter
            ui.text(view.x + 12.0, ly + 2.0, FontKind::Mono, 10.5, alpha(TEXT_FAINT, 0.55), &format!("{:>4}", i + 1));
            ui.text_clip(view.x + 54.0, ly, FontKind::Mono, 13.0, col, line, view.w - 76.0);
        }
    }
    ui.pop_clip();
    // Footer hint inside the log frame (bottom-left, tiny).
    let meta = format!("{} LINES  ·  OFFSET {:.0}  ·  {} ", lines.len(), v.log_scroll, if v.log_autoscroll { "AUTO-SCROLL" } else { "MANUAL" });
    ui.text(view.x + 14.0, view.bottom() + 4.0, FontKind::Mono, 10.5, alpha(TEXT_FAINT, 0.9), &meta);
}

/// Sort key extracted from the leading "[YYYY-MM-DD HH:MM:SS.mmm]" timestamp, if present.
fn line_key(line: &str) -> String {
    if line.starts_with('[') {
        if let Some(end) = line.find(']') {
            return line[1..end].to_string();
        }
    }
    String::new()
}

// ---------------------------------------------------------------------------
// Status bar
// ---------------------------------------------------------------------------
fn draw_statusbar(ui: &mut Ui<'_>, v: &mut View, info: &AppInfo, r: Rect) {
    ui.rect(r, alpha(rgb(4, 8, 15), 0.95), 0.0);
    ui.rect(Rect::new(r.x, r.y, r.w, 1.0), alpha(CYAN, 0.16), 0.0);
    let cy = r.cy();
    let t = ui.time;
    let col = if v.backend_online { GREEN } else { RED };
    let blink = 0.55 + 0.45 * (t * 2.2).sin();
    ui.add_circle_glow(r.x + 16.0, cy, 9.0, alpha(col, 1.0), 0.4 * blink);
    ui.circle(r.x + 16.0, cy, 3.0, col);
    let mut x = r.x + 26.0;
    x += ui.text(x, vcenter_y(cy, FontKind::Mono, 11.0), FontKind::Mono, 11.0, alpha(col, 0.95), if v.backend_online { "SCM LINK ONLINE" } else { "SCM LINK OFFLINE" }) + 16.0;
    ui.text(x, vcenter_y(cy, FontKind::Mono, 11.0), FontKind::Mono, 11.0, alpha(TEXT_FAINT, 0.95), &info.gpu);
    // right side
    let rx = r.right() - 14.0;
    let cw = ui.text_right(rx, vcenter_y(cy, FontKind::Mono, 11.0), FontKind::Mono, 11.0, alpha(TEXT_DIM, 0.95), &info.clock);
    let fx = rx - cw - 18.0;
    let fw = ui.text_right(fx, vcenter_y(cy, FontKind::Mono, 11.0), FontKind::Mono, 11.0, alpha(TEXT_FAINT, 0.95), &format!("{:.0} FPS", info.fps));
    let ax = fx - fw - 18.0;
    let acol = if info.admin { GREEN } else { AMBER };
    ui.text_right(ax, vcenter_y(cy, FontKind::Mono, 11.0), FontKind::Mono, 11.0, alpha(acol, 0.95), if info.admin { "ADMIN ▲" } else { "STANDARD USER" });
}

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

fn draw_ambient_fx(ui: &mut Ui<'_>, v: &View, vw: f32, vh: f32) {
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

// ---------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------
fn draw_toasts(ui: &mut Ui<'_>, v: &mut View, vw: f32, vh: f32) {
    let mut y = vh - STATUSBAR_H - 14.0;
    let w = 384.0;
    let x = vw - 18.0 - w;
    for t in v.toasts.iter().rev() {
        let ap = ((4.6 - t.ttl) / 0.24).clamp(0.0, 1.0);
        let appear = 1.0 - (1.0 - ap).powi(3); // ease-out cubic
        let fade = (t.ttl / 0.35).clamp(0.0, 1.0);
        let k = appear.min(fade);
        let (col, label, glyph) = match t.kind {
            ToastKind::Ok => (GREEN, "OK", "✓"),
            ToastKind::Err => (RED, "ERR", "!"),
            ToastKind::Info => (CYAN, "INFO", "i"),
        };
        let h = 56.0;
        y -= h;
        let r = Rect::new(x + (1.0 - appear) * 44.0, y, w, h);
        let pulse = 0.5 + 0.5 * (ui.time * 3.6 + t.ttl).sin();
        ui.rect(r, alpha(rgb(9, 17, 29), 0.96 * k), 8.0);
        ui.rect_border(r, alpha(col, 0.1 * k), alpha(col, 0.6 * k), 1.0, 8.0);
        ui.glow_box(r, alpha(col, 0.4), 14.0 + 3.0 * pulse, (0.20 + 0.10 * pulse) * k, 8.0);
        // top highlight sweeps in with the slide
        ui.rect(Rect::new(r.x + 10.0, r.y + 1.0, (w - 20.0) * appear, 1.0), alpha(mix(col, WHITE, 0.5), 0.35 * k), 0.5);
        ui.rect(Rect::new(r.x, r.y + 8.0, 3.0, h - 16.0), alpha(col, k), 1.5);
        // badge with a soft expanding ring on arrival
        if ap < 1.0 {
            ui.ring(r.x + 24.0, r.cy(), 9.0 + 10.0 * ap, 1.4, alpha(col, 0.5 * (1.0 - ap) * fade));
        }
        ui.circle(r.x + 24.0, r.cy(), 9.0, alpha(col, 0.2 * k));
        ui.ring(r.x + 24.0, r.cy(), 9.0, 1.2, alpha(col, (0.8 + 0.1 * pulse) * k));
        ui.add_circle_glow(r.x + 24.0, r.cy(), 16.0, alpha(col, 1.0), 0.16 * k);
        let th = 11.0 * FontKind::BodyBold.line_h();
        ui.text_center(r.x + 24.0, r.cy() - th * 0.5 + 0.5, FontKind::BodyBold, 11.0, alpha(col, k), glyph);
        ui.text(r.x + 42.0, r.y + 11.0, FontKind::Mono, 10.5, alpha(col, 0.9 * k), label);
        ui.text_clip(r.x + 42.0, r.y + 26.0, FontKind::Body, 13.5, alpha(TEXT, k), &t.text, w - 60.0);
        // remaining time bar + head spark
        let bw = (w - 56.0) * (t.ttl / 4.6).clamp(0.0, 1.0);
        ui.rect(Rect::new(r.x + 42.0, r.bottom() - 6.0, bw, 2.0), alpha(col, 0.55 * k), 1.0);
        ui.glow_box(Rect::new(r.x + 42.0 + bw - 2.0, r.bottom() - 7.0, 3.0, 4.0), alpha(col, 0.7), 5.0, 0.35 * k, 1.5);
        y -= 8.0;
    }
}
