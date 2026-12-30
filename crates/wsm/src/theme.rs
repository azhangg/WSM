//! Cyberpunk theme tokens.
#![allow(dead_code)]

pub type C = [f32; 4];

pub const fn rgb(r: u8, g: u8, b: u8) -> C {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}
pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> C {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a]
}

pub const CYAN: C = rgb(34, 244, 255);
pub const CYAN_SOFT: C = rgb(130, 240, 255);
pub const MAGENTA: C = rgb(255, 59, 212);
pub const PINK: C = rgb(255, 122, 225);
pub const VIOLET: C = rgb(138, 92, 255);
pub const ACID: C = rgb(230, 255, 77);
pub const GREEN: C = rgb(61, 255, 162);
pub const RED: C = rgb(255, 77, 109);
pub const AMBER: C = rgb(255, 184, 76);
pub const WHITE: C = [1.0, 1.0, 1.0, 1.0];
pub const TEXT: C = rgb(236, 243, 252);
pub const TEXT_DIM: C = rgb(172, 192, 218);
pub const TEXT_FAINT: C = rgb(126, 148, 178);
pub const INK: C = rgb(5, 9, 16);

pub const BG_DEEP: C = rgb(4, 6, 11);
pub const PANEL: C = rgba(8, 15, 26, 0.94);
pub const PANEL_2: C = rgba(11, 21, 36, 0.95);
pub const INSET: C = rgba(5, 10, 18, 0.93);
pub const LINE: C = rgba(86, 128, 172, 0.46);
pub const LINE_SOFT: C = rgba(86, 128, 172, 0.22);

pub fn alpha(c: C, a: f32) -> C {
    [c[0], c[1], c[2], a]
}

pub fn a(c: C, alpha: f32) -> C {
    [c[0], c[1], c[2], alpha]
}

pub fn mix(x: C, y: C, t: f32) -> C {
    let t = t.clamp(0.0, 1.0);
    [
        x[0] + (y[0] - x[0]) * t,
        x[1] + (y[1] - x[1]) * t,
        x[2] + (y[2] - x[2]) * t,
        x[3] + (y[3] - x[3]) * t,
    ]
}

pub fn status_color(state: u32) -> C {
    match state {
        4 => GREEN,
        7 => AMBER,
        1 => rgb(110, 130, 158),
        2 | 5 => CYAN,
        3 | 6 => AMBER,
        _ => TEXT_FAINT,
    }
}

pub fn status_label(state: u32) -> &'static str {
    match state {
        1 => "STOPPED",
        2 => "STARTING",
        3 => "STOPPING",
        4 => "RUNNING",
        5 => "RESUMING",
        6 => "PAUSING",
        7 => "PAUSED",
        _ => "UNKNOWN",
    }
}

pub fn status_cn(state: u32) -> &'static str {
    match state {
        1 => "已停止",
        2 => "启动中",
        3 => "停止中",
        4 => "运行中",
        5 => "恢复中",
        6 => "暂停中",
        7 => "已暂停",
        _ => "未知",
    }
}

pub const TITLEBAR_H: f32 = 46.0;
pub const SIDEBAR_W: f32 = 340.0;
pub const STATUSBAR_H: f32 = 26.0;
pub const HEADER_H: f32 = 132.0;
pub const TABBAR_H: f32 = 46.0;
pub const ROW_H: f32 = 64.0;
pub const INPUT_H: f32 = 36.0;
