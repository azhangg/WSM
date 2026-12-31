//! Single-line and multi-line text input widgets (selection, editing, scrolling).

use super::*;

impl Ui<'_> {
    /// Text input widget. Returns true when the value changed.
    pub fn text_input(&mut self, id: &str, value: &mut String, r: Rect, opts: InputOpts) -> bool {
        let hovered = self.hovered(r);
        let focused = self.focus.as_deref() == Some(id);
        let hov = self.anim(anim_key("hov", id), if hovered { 1.0 } else { 0.0 });
        let mut changed = false;
        if !self.edits.contains_key(id) {
            self.edits.insert(id.to_string(), EditState::default());
        }

        // ---- click and drag handling ----
        let size = 14.5;
        let kind = if opts.mono { FontKind::Mono } else { FontKind::Body };
        let pad_x = 10.0;
        let tx = r.x + pad_x;
        let avail = (r.w - pad_x * 2.0).max(1.0);
        let mut display_chars = std::mem::take(&mut self.scratch.chars);
        let mut prefix = std::mem::take(&mut self.scratch.widths);
        display_chars.clear();
        if opts.password {
            display_chars.extend(value.chars().map(|_| '•'));
        } else {
            display_chars.extend(value.chars());
        }
        let char_len = display_chars.len();
        // Cumulative glyph widths, shared by hit testing and scrolling.
        prefix.clear();
        prefix.push(0.0f32);
        let mut acc = 0.0f32;
        for ch in &display_chars {
            acc += self.measure_char(kind, size, *ch);
            prefix.push(acc);
        }
        let total_w = prefix[char_len];
        let max_scroll = (total_w - avail).max(0.0);

        {
            let st = self.edits.get_mut(id).unwrap();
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
            let (st_caret, st_sel) = {
                let st = self.edits.get(id).unwrap();
                (st.caret, st.sel)
            };
            let chars_len = value.chars().count();
            let anchor0 = st_caret.min(chars_len);
            let mut caret = anchor0;
            let mut sel = st_sel.map(|s| s.min(chars_len));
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
                        sel = if self.input.shift { Some(sel.unwrap_or(anchor0)) } else { None };
                        blink_reset = true;
                    }
                    Key::Right => {
                        if caret < chars_len {
                            caret += 1;
                        }
                        sel = if self.input.shift { Some(sel.unwrap_or(anchor0)) } else { None };
                        blink_reset = true;
                    }
                    Key::Home => {
                        caret = 0;
                        sel = if self.input.shift { Some(sel.unwrap_or(anchor0)) } else { None };
                        blink_reset = true;
                    }
                    Key::End => {
                        caret = chars_len;
                        sel = if self.input.shift { Some(sel.unwrap_or(anchor0)) } else { None };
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
                    _ => {}
                }
            }

            // Text (keyboard + IME commit).
            let typed: &str = self.input.text.as_str();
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
            let st = self.edits.get_mut(id).unwrap();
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

        display_chars.clear();
        if opts.password {
            display_chars.extend(value.chars().map(|_| '•'));
        } else {
            display_chars.extend(value.chars());
        }
        let char_len = display_chars.len();
        prefix.clear();
        prefix.push(0.0f32);
        let mut acc = 0.0f32;
        for ch in &display_chars {
            acc += self.measure_char(kind, size, *ch);
            prefix.push(acc);
        }
        let (caret, sel, scroll_old) = {
            let st = self.edits.get(id).unwrap();
            (st.caret.min(char_len), st.sel.map(|s| s.min(char_len)), st.scroll)
        };
        let preedit: Option<&str> = if focused { self.input.preedit.as_deref() } else { None };

        // Glyph widths after any keyboard edit this frame.
        let caret_px = prefix[caret];
        let draw_max_scroll = (prefix[char_len] - avail).max(0.0);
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
        self.edits.get_mut(id).unwrap().scroll = scroll;

        let inner_clip = Rect::new(r.x + 4.0, r.y + 2.0, r.w - 8.0, r.h - 4.0);
        self.push_clip(inner_clip);
        let line_h = size * kind.line_h();
        let ty = r.cy() - line_h * 0.5;

        // Selection highlight
        if focused {
            if let Some(anchor) = sel {
                if anchor != caret {
                    let (a, b) = if anchor < caret { (anchor, caret) } else { (caret, anchor) };
                    let xa = tx - scroll + prefix[a];
                    let xb = tx - scroll + prefix[b];
                    self.rect(Rect::new(xa, r.y + 6.0, (xb - xa).max(1.0), r.h - 12.0), alpha(CYAN, 0.22), 2.0);
                }
            }
        }

        // Text or placeholder
        if char_len == 0 && preedit.is_none() {
            self.text(tx, ty, FontKind::Body, size, alpha(TEXT_FAINT, 0.95), opts.placeholder);
        } else {
            let col = if focused { TEXT } else { rgb(228, 238, 250) };
            self.text_chars(tx - scroll, ty, kind, size, col, &display_chars);
        }

        // IME preedit
        let mut preedit_w = 0.0f32;
        if let Some(p) = preedit {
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
        self.scratch.chars = display_chars;
        self.scratch.widths = prefix;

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
            let cw = self.measure_char(kind, size, chars[i]);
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
        let hov = self.anim(anim_key("hov", id), if hovered { 1.0 } else { 0.0 });
        let mut changed = false;
        let size = 13.5f32;
        let kind = if opts.mono { FontKind::Mono } else { FontKind::Body };
        let line_h = 20.0f32;
        let pad_x = 11.0f32;
        let pad_y = 7.0f32;
        let view_h = (r.h - pad_y * 2.0).max(line_h);
        if !self.edits.contains_key(id) {
            self.edits.insert(id.to_string(), EditState::default());
        }
        let mut chars = std::mem::take(&mut self.scratch.chars);
        let mut lines = std::mem::take(&mut self.scratch.lines);
        build_lines_into(value, &mut chars, &mut lines);

        // ---- click and drag handling ----
        {
            let tx = r.x + pad_x;
            let top_y = r.y + pad_y;
            let max_scroll = ((lines.len() as f32 * line_h) - view_h).max(0.0);
            let st_snap = self.edits.get(id).cloned().unwrap_or_default();
            let st = self.edits.get_mut(id).unwrap();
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
                let st = self.edits.get_mut(id).unwrap();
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
                let st = self.edits.get_mut(id).unwrap();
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
            let total = chars.len();
            let (st_caret, st_sel) = {
                let st = self.edits.get(id).unwrap();
                (st.caret, st.sel)
            };
            let mut caret = st_caret.min(total);
            let mut sel = st_sel.map(|s| s.min(total));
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
                let typed: &str = self.input.text.as_str();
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
            let st = self.edits.get_mut(id).unwrap();
            st.caret = caret.min(value.chars().count());
            st.sel = sel;
            if changed || blink_reset {
                st.blink = 0.0;
            }
        }

        // ---- drawing ----
        build_lines_into(value, &mut chars, &mut lines);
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
            let st = self.edits.get(id).unwrap();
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
            self.edits.get_mut(id).unwrap().scroll_y = scroll_y;
        }
        let inner_clip = Rect::new(r.x + 4.0, r.y + 3.0, r.w - 8.0, r.h - 6.0);
        self.push_clip(inner_clip);
        let tx = r.x + pad_x;
        let top_y = r.y + pad_y;
        let preedit: Option<&str> = if focused { self.input.preedit.as_deref() } else { None };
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
                            let xa = tx + self.measure_chars(kind, size, &chars[a..la]);
                            let xb = tx + self.measure_chars(kind, size, &chars[a..lb]);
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
                let y = top_y + li as f32 * line_h - scroll_y;
                let col = if focused { TEXT } else { rgb(228, 238, 250) };
                self.text_chars(tx, y, kind, size, col, &chars[a..b]);
            }
            let mut preedit_w = 0.0f32;
            let line_start = lines[cline].0;
            let px = tx + self.measure_chars(kind, size, &chars[line_start..caret]);
            let py = top_y + cline as f32 * line_h - scroll_y;
            if let Some(p) = preedit {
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
        self.scratch.chars = chars;
        self.scratch.lines = lines;
        changed
    }
}
