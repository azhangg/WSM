//! Buttons, checkboxes, segmented controls and steppers.

use super::*;

impl Ui<'_> {
    // ------------------------------------------------------------------
    // widgets
    // ------------------------------------------------------------------
    pub fn button(&mut self, id: &str, r: Rect, label: &str, sub: &str, kind: BtnKind, enabled: bool) -> bool {
        let hovered = enabled && self.hovered(r);
        let hov = self.anim(anim_key("hov", id), if hovered { 1.0 } else { 0.0 });
        let press = self.anim(anim_key("press", id), if hovered && self.input.mouse_down { 1.0 } else { 0.0 });
        let clicked = hovered && self.input.clicked;
        let fx = self.pulse_key(anim_key("click", id), clicked, 0.30);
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
            BtnKind::Ghost | BtnKind::Danger | BtnKind::Subtle => {
                let (acc, base_fill, base_border, base_text) = match kind {
                    BtnKind::Ghost => (CYAN, 0.09, 0.36, CYAN_SOFT),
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
        let hov = self.anim(anim_key("hov", id), if hovered { 1.0 } else { 0.0 });
        let press = self.anim(anim_key("press", id), if hovered && self.input.mouse_down { 1.0 } else { 0.0 });
        let clicked = hovered && self.input.clicked;
        let fx = self.pulse_key(anim_key("click", id), clicked, 0.26);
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
        let hov = self.anim(anim_key("hov", id), if hovered { 1.0 } else { 0.0 });
        let press = self.anim(anim_key("press", id), if hovered && self.input.mouse_down { 1.0 } else { 0.0 });
        let clicked = hovered && self.input.clicked;
        let fx = self.pulse_key(anim_key("click", id), clicked, 0.26);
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
        let hov = self.anim(anim_key("hov", id), if hovered { 1.0 } else { 0.0 });
        let chk = self.anim(anim_key("chk", id), if *checked { 1.0 } else { 0.0 });
        let clicked = hovered && self.input.clicked;
        let fx = self.pulse_key(anim_key("click", id), clicked, 0.26);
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
            let hov = self.anim(anim_key_idx("hov", id, i), if hovered { 1.0 } else { 0.0 });
            let sel_k = self.anim(anim_key_idx("sel", id, i), if selected { 1.0 } else { 0.0 });
            let press = self.anim(anim_key_idx("press", id, i), if hovered && self.input.mouse_down { 1.0 } else { 0.0 });
            let clicked = hovered && self.input.clicked && !selected;
            let fx = self.pulse_key(anim_key_idx("click", id, i), clicked, 0.26);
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
        let hov_l_a = self.anim(anim_key("hov:l", id), if hov_l { 1.0 } else { 0.0 });
        let hov_r_a = self.anim(anim_key("hov:r", id), if hov_r { 1.0 } else { 0.0 });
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
}
