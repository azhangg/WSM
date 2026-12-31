//! Translation of winit input events into the immediate-mode UI input snapshot.

use super::*;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta};
use winit::keyboard::{Key, NamedKey};

impl App {
    pub(super) fn on_cursor_moved(&mut self, position: PhysicalPosition<f64>) {
        self.input.mouse = (position.x as f32 / self.scale, position.y as f32 / self.scale);
    }

    pub(super) fn on_cursor_left(&mut self) {
        // While a button is held the window keeps mouse capture, so keep
        // the last pointer position for drag-selection auto-scroll.
        if !self.input.mouse_down {
            self.input.mouse = (-1000.0, -1000.0);
        }
    }

    pub(super) fn on_mouse_input(&mut self, state: ElementState, button: MouseButton) {
        match button {
                MouseButton::Left => {
                    if state == ElementState::Pressed {
                        let now = Instant::now();
                        let pos = self.input.mouse;
                        let seq = match self.last_click {
                            Some((t, p, n))
                                if now.duration_since(t).as_secs_f64()
                                    <= platform::double_click_secs()
                                    && (p.0 - pos.0).abs() <= 5.0
                                    && (p.1 - pos.1).abs() <= 5.0 =>
                            {
                                if n >= 3 { 1 } else { n + 1 }
                            }
                            _ => 1,
                        };
                        self.last_click = Some((now, pos, seq));
                        self.input.press_pos = pos;
                        self.input.click_count = seq;
                        self.input.mouse_down = true;
                        self.input.clicked = true;
                    } else {
                        self.input.mouse_down = false;
                    }
                }
                MouseButton::Right => {
                    if state == ElementState::Pressed {
                        self.input.right_clicked = true;
                    }
                }
                _ => {}
        }
    }

    pub(super) fn on_mouse_wheel(&mut self, delta: MouseScrollDelta) {
        self.input.wheel += match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(p) => (p.y as f32) / 48.0,
        };
    }

    pub(super) fn on_modifiers_changed(&mut self, state: ModifiersState) {
        self.mods = state;
    }

    pub(super) fn on_keyboard_input(&mut self, event: KeyEvent) {
                if event.state == ElementState::Pressed {
                    match &event.logical_key {
                        Key::Named(NamedKey::Enter) => self.input.keys.push(UiKey::Enter),
                        Key::Named(NamedKey::Escape) => self.input.keys.push(UiKey::Escape),
                        Key::Named(NamedKey::Tab) => self.input.keys.push(UiKey::Tab),
                        Key::Named(NamedKey::Backspace) => self.input.keys.push(UiKey::Backspace),
                        Key::Named(NamedKey::Delete) => self.input.keys.push(UiKey::Delete),
                        Key::Named(NamedKey::ArrowLeft) => self.input.keys.push(UiKey::Left),
                        Key::Named(NamedKey::ArrowRight) => self.input.keys.push(UiKey::Right),
                        Key::Named(NamedKey::ArrowUp) => self.input.keys.push(UiKey::Up),
                        Key::Named(NamedKey::ArrowDown) => self.input.keys.push(UiKey::Down),
                        Key::Named(NamedKey::Home) => self.input.keys.push(UiKey::Home),
                        Key::Named(NamedKey::End) => self.input.keys.push(UiKey::End),
                        Key::Named(NamedKey::F5) => self.input.keys.push(UiKey::F5),
                        Key::Named(NamedKey::PageUp) => self.input.keys.push(UiKey::PageUp),
                        Key::Named(NamedKey::PageDown) => self.input.keys.push(UiKey::PageDown),
                        Key::Named(NamedKey::Space) => {
                            if !self.mods.control_key() {
                                self.input.text.push(' ');
                            }
                        }
                        Key::Character(s) => {
                            self.input.text.push_str(s);
                        }
                        _ => {}
                    }
                }
    }

    pub(super) fn on_ime(&mut self, ime: Ime) {
        match ime {
            Ime::Commit(s) => self.input.text.push_str(&s),
            Ime::Preedit(s, _) => {
                self.input.preedit = if s.is_empty() { None } else { Some(s) };
            }
            _ => {}
        }
    }

    pub(super) fn on_focus_changed(&mut self, focused: bool) {
        if !focused {
            self.input.mouse_down = false;
            self.input.preedit = None;
            self.last_click = None;
            for st in self.ui_state.edits.values_mut() {
                st.dragging = false;
            }
        }
    }
}
