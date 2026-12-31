//! Application orchestrator: winit event handling, input translation, backend
//! message pumping, command handling and frame rendering.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::ModifiersState;
use winit::window::{Window, WindowId};

use crate::backend::{self, ActionKind, BackendHandle, BackendMsg};
use crate::fonts::TextSystem;
use crate::fx::{self, AmbientKind};
use crate::gfx::{BurstRequest, DrawList, FrameInfo, Gfx};
use crate::platform;
use crate::screens::{self, AppInfo};
use crate::ui::{EditState, Key as UiKey, RawInput, ScrollDrag, Ui, UiScratch};
use crate::view::{ConfirmAction, ConfirmDraft, EditDraft, InstallDraft, Modal, ToastKind, UiCmd, View};

mod demo;
mod input;

pub use demo::DemoOptions;

pub struct UiState {
    pub focus: Option<String>,
    pub edits: HashMap<String, EditState>,
    pub anims: HashMap<u64, f32>,
    pub scroll_drag: Option<ScrollDrag>,
    pub scratch: UiScratch,
}

impl UiState {
    fn new() -> Self {
        Self {
            focus: None,
            edits: HashMap::new(),
            anims: HashMap::new(),
            scroll_drag: None,
            scratch: UiScratch::default(),
        }
    }
}

pub struct App {
    demo: DemoOptions,
    demo_phase: u8,
    window: Option<Arc<Window>>,
    gfx: Option<Gfx>,
    text: Option<TextSystem>,
    dl: DrawList,
    ui_state: UiState,
    input: RawInput,
    view: View,
    backend: BackendHandle,
    backend_rx: Receiver<BackendMsg>,
    backend_selected: Option<String>,
    admin: bool,
    mods: ModifiersState,
    start: Instant,
    last_frame: Instant,
    time: f32,
    fps: f32,
    frame_count: u64,
    burst_queue: VecDeque<BurstRequest>,
    screenshot_path: Option<PathBuf>,
    screenshot_done: bool,
    scale: f32,
    ime_on: bool,
    startup_logged: bool,
    snapshot_arrived: bool,
    window_shown: bool,
    frames_presented: u32,
    file_dialog_rx: Option<Receiver<Option<PathBuf>>>,
    /// Frames during which Esc is ignored after the native file dialog closes, so
    /// a key press meant for the dialog can never dismiss the install wizard.
    esc_guard_frames: u32,
    /// Timestamp, logical position and count of the last left-button press,
    /// used to detect double / triple clicks.
    last_click: Option<(Instant, (f32, f32), u8)>,
    /// Debug/screenshot helper: repeatedly fire a CRT pulse (WSM_DEMO_CRT:
    /// "1" = full-window system pulse, "title" = big-title region pulse).
    demo_crt: u8,
    /// Cached status-bar labels (refreshed only on startup / second tick).
    gpu_label: String,
    clock_label: String,
    clock_sec: i64,
    /// Reused command buffer for draining `view.cmds` without per-frame allocs.
    cmd_buf: Vec<UiCmd>,
}

impl App {
    pub fn new(screenshot_path: Option<PathBuf>, demo: DemoOptions) -> Self {
        let (backend, backend_rx) = backend::spawn();
        let admin = platform::is_admin();
        let now = Instant::now();
        let fx_forced = std::env::var("WSM_DEMO_FX")
            .ok()
            .and_then(|s| AmbientKind::from_name(&s));
        let demo_crt = demo::demo_crt_from_env();
        let mut view = View::new();
        view.ambient.set_forced(fx_forced);
        Self {
            demo,
            demo_phase: 0,
            window: None,
            gfx: None,
            text: None,
            dl: DrawList::default(),
            ui_state: UiState::new(),
            input: RawInput::default(),
            view,
            backend,
            backend_rx,
            backend_selected: None,
            admin,
            mods: ModifiersState::empty(),
            start: now,
            last_frame: now,
            time: 0.0,
            fps: 60.0,
            frame_count: 0,
            burst_queue: VecDeque::new(),
            screenshot_path,
            screenshot_done: false,
            scale: 1.0,
            ime_on: false,
            startup_logged: false,
            snapshot_arrived: false,
            window_shown: false,
            frames_presented: 0,
            file_dialog_rx: None,
            esc_guard_frames: 0,
            last_click: None,
            demo_crt,
            gpu_label: String::new(),
            clock_label: String::new(),
            clock_sec: i64::MIN,
            cmd_buf: Vec::new(),
        }
    }

    fn push_burst(&mut self, x: f32, y: f32, count: u32, color: f32, power: f32, radius: f32) {
        if self.burst_queue.len() >= 12 {
            self.burst_queue.pop_front();
        }
        self.burst_queue.push_back(BurstRequest {
            x,
            y,
            count: count.min(900),
            power,
            color,
            radius,
        });
    }

    fn handle_cmd(&mut self, cmd: UiCmd, window: &Arc<Window>, event_loop: &ActiveEventLoop) {
        match cmd {
            UiCmd::Action(a) => self.backend.action(a),
            UiCmd::Burst { x, y, count, color, power, radius } => self.push_burst(x, y, count, color, power, radius),
            UiCmd::Glitch(g) => {
                self.view.glitch = self.view.glitch.max(g);
                if g >= 0.3 {
                    self.view.trigger_system_crt((0.38 + g * 0.9).min(1.0), self.time * 11.0);
                }
            }
            UiCmd::Copy(s) => platform::clipboard_set(&s),
            UiCmd::OpenFolder(p) => platform::open_in_explorer(&p),
            UiCmd::Toast(k, t) => {
                if matches!(k, ToastKind::Err) {
                    self.view.trigger_system_crt(0.6, self.time * 17.0);
                }
                self.view.push_toast(k, t);
            }
            UiCmd::WindowMinimize => window.set_minimized(true),
            UiCmd::WindowMaximize => window.set_maximized(!window.is_maximized()),
            UiCmd::WindowClose => event_loop.exit(),
            UiCmd::PickExe => self.spawn_file_dialog(),
        }
    }

    /// Open the native executable picker on a dedicated STA worker thread. Running
    /// it off the UI thread keeps our render loop alive and, more importantly,
    /// stops the dialog's Esc/Enter key presses from reaching this window's input
    /// queue (which previously closed the install modal).
    fn spawn_file_dialog(&mut self) {
        if self.file_dialog_rx.is_some() {
            return;
        }
        let window = self.window.clone();
        let (tx, rx) = mpsc::channel();
        self.file_dialog_rx = Some(rx);
        self.view.file_dialog_open = true;
        let spawned = std::thread::Builder::new()
            .name("wsm-filedlg".into())
            .spawn(move || {
                let mut dlg = rfd::FileDialog::new()
                    .set_title("选择要托管的程序")
                    .add_filter("可执行文件", &["exe", "bat", "cmd", "com"]);
                if let Some(w) = &window {
                    dlg = dlg.set_parent(w.as_ref());
                }
                let res = dlg.pick_file();
                let _ = tx.send(res);
            });
        if spawned.is_err() {
            self.file_dialog_rx = None;
            self.view.file_dialog_open = false;
            self.view.push_toast(ToastKind::Err, "无法启动文件选择对话框");
        }
    }

    fn poll_file_dialog(&mut self) {
        let Some(rx) = &self.file_dialog_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(res) => {
                self.file_dialog_rx = None;
                self.view.file_dialog_open = false;
                self.esc_guard_frames = 12;
                let had_path = res.is_some();
                self.view.apply_exe_pick(res);
                if had_path {
                    self.view.glitch = self.view.glitch.max(0.18);
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.file_dialog_rx = None;
                self.view.file_dialog_open = false;
                self.esc_guard_frames = 12;
            }
        }
    }

    fn pump_backend(&mut self) {
        while let Ok(msg) = self.backend_rx.try_recv() {
            match msg {
                BackendMsg::Snapshot(list) => {
                    self.snapshot_arrived = true;
                    self.view.update_snapshot(list);
                }
                BackendMsg::Detail(d) => self.view.update_detail(*d),
                BackendMsg::Online(b) => {
                    if self.view.backend_online != b {
                        self.view.trigger_system_crt(0.55, self.time * 19.0);
                    }
                    self.view.backend_online = b;
                }
                BackendMsg::ActionResult { action, target, result } => {
                    self.on_action_result(action, target, result);
                }
            }
        }
    }

    fn close_busy_modal(&mut self) {
        if let Some(m) = &self.view.modal {
            if m.is_busy() {
                self.view.modal = None;
                self.ui_state.focus = None;
            }
        }
    }

    fn on_action_result(&mut self, action: ActionKind, target: String, result: Result<String, String>) {
        match result {
            Ok(msg) => {
                self.view.glitch = self.view.glitch.max(0.45);
                self.view.trigger_system_crt(
                    if matches!(action, ActionKind::Install) { 1.0 } else { 0.85 },
                    self.time * 23.0,
                );
                let burst_color = match action {
                    ActionKind::Stop | ActionKind::Uninstall => 1.0,
                    ActionKind::Install => 2.0,
                    _ => 0.0,
                };
                let lb = self.view.last_burst;
                if lb.2 > 0.0 {
                    self.push_burst(lb.0 + lb.2 * 0.5, lb.1 + lb.3 * 0.5, 64, burst_color, 1.15, (lb.2.min(lb.3) * 0.25).clamp(4.0, 18.0));
                }
                match action {
                    ActionKind::Install => {
                        self.close_busy_modal();
                        self.view.select(Some(target.clone()));
                        self.view.scroll_to_selected = true;
                        self.ui_state.focus = None;
                        // Celebratory burst across the detail area.
                        let (w, h) = self.viewport_logical();
                        self.push_burst(w * 0.62, h * 0.34, 320, 0.0, 1.35, 110.0);
                        self.push_burst(w * 0.62, h * 0.34, 200, 1.0, 1.0, 70.0);
                        self.view.glitch = 0.75;
                    }
                    ActionKind::Uninstall => {
                        self.close_busy_modal();
                        if self.view.selected.as_deref() == Some(target.as_str()) {
                            self.view.select(None);
                        }
                        self.ui_state.focus = None;
                    }
                    ActionKind::ApplyEdit => {
                        self.close_busy_modal();
                        self.ui_state.focus = None;
                    }
                    ActionKind::SaveConfig => {
                        self.view.cfg_dirty = false;
                        self.view.cfg_error = None;
                        self.view.cfg_form = None; // forces a reload from the fresh backend detail
                    }
                    ActionKind::Stop | ActionKind::Start | ActionKind::Restart | ActionKind::Pause | ActionKind::Continue => {
                        self.close_busy_modal();
                        self.ui_state.focus = None;
                    }
                }
                self.view.push_toast(ToastKind::Ok, msg);
            }
            Err(e) => {
                self.view.glitch = self.view.glitch.max(0.55);
                self.view.trigger_system_crt(0.95, self.time * 29.0);
                let lb = self.view.last_burst;
                if lb.2 > 0.0 {
                    self.push_burst(lb.0 + lb.2 * 0.5, lb.1 + lb.3 * 0.5, 26, 1.0, 0.7, 10.0);
                }
                if let Some(m) = &mut self.view.modal {
                    if m.is_busy() {
                        m.set_error(e.clone());
                    }
                }
                self.view.push_toast(ToastKind::Err, format!("操作失败：{e}"));
            }
        }
    }

    fn viewport_logical(&self) -> (f32, f32) {
        match &self.gfx {
            Some(g) => g.logical_size(),
            None => (1480.0, 920.0),
        }
    }

    fn handle_key_nav(&mut self) {
        if self.view.modal.is_some() || self.ui_state.focus.is_some() {
            return;
        }
        let up = self.input.keys.contains(&UiKey::Up);
        let down = self.input.keys.contains(&UiKey::Down);
        if !up && !down {
            return;
        }
        if self.view.visible.is_empty() {
            return;
        }
        let cur = self
            .view
            .selected
            .as_ref()
            .and_then(|name| self.view.visible.iter().position(|&i| &self.view.services[i].name == name));
        let next = match (cur, up, down) {
            (None, _, _) => 0usize,
            (Some(p), true, _) => p.saturating_sub(1),
            (Some(p), _, true) => (p + 1).min(self.view.visible.len() - 1),
            _ => return,
        };
        // Skip only when the selection actually changes.
        if cur == Some(next) {
            return;
        }
        let idx = self.view.visible[next];
        let name = self.view.services[idx].name.clone();
        self.view.select(Some(name));
        self.view.glitch = self.view.glitch.max(0.25);
        self.view.trigger_system_crt(0.55, self.time * 37.0);
        let (vw, vh) = self.viewport_logical();
        let _ = (vw, vh);
    }

    fn draw_frame(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0, 0.1);
        self.last_frame = now;
        self.time += dt;
        self.frame_count += 1;
        if dt > 0.0005 {
            self.fps = self.fps * 0.93 + (1.0 / dt) * 0.07;
        }

        // Keep the UI input snapshot's modifier flags in sync with the real
        // modifier state (used by text inputs / text areas for Ctrl+A/C/V and
        // Shift+selection).
        self.input.ctrl = self.mods.control_key();
        self.input.shift = self.mods.shift_key();
        self.pump_backend();
        self.poll_file_dialog();
        if !matches!(self.view.modal, Some(Modal::Install(_))) {
            self.view.file_dialog_open = false;
        }

        // Drop text-input focus that belonged to a modal which has been closed.
        if self.view.modal.is_none() {
            if let Some(f) = &self.ui_state.focus {
                if f.starts_with("ins:") || f.starts_with("edit:") || f.starts_with("confirm:") {
                    self.ui_state.focus = None;
                }
            }
        }

        self.step_demo();

        // Global shortcuts.
        let ctrl = self.mods.control_key();
        if ctrl && self.input.text.to_ascii_lowercase().contains('f') && self.view.modal.is_none() {
            self.ui_state.focus = Some("side.search".into());
            self.input.text.clear();
        }
        if ctrl && self.input.text.to_ascii_lowercase().contains('n') && self.view.modal.is_none() {
            // Ctrl+N: deploy a new hosted service from anywhere in the app.
            self.view.modal = Some(Modal::Install(InstallDraft::new()));
            self.view.glitch = self.view.glitch.max(0.4);
            self.view.trigger_system_crt(0.65, self.time * 31.0);
            self.input.text.clear();
        }
        if self.input.keys.contains(&UiKey::F5) {
            self.backend.refresh();
        }
        if self.input.keys.contains(&UiKey::Escape) && self.view.modal.is_none() {
            self.ui_state.focus = None;
        }
        // While the native picker is open (and briefly after it closes), Escape
        // belongs to the dialog: never let it dismiss the install wizard.
        if self.view.file_dialog_open || self.esc_guard_frames > 0 {
            self.input.keys.retain(|k| *k != UiKey::Escape);
            self.esc_guard_frames = self.esc_guard_frames.saturating_sub(1);
        }
        self.handle_key_nav();

        self.view.tick(dt);
        self.view.cmds.clear();

        // Refresh the wall-clock label at most once per second.
        let sec = chrono::Local::now().timestamp();
        if sec != self.clock_sec {
            self.clock_sec = sec;
            self.clock_label = chrono::Local::now().format("%H:%M:%S").to_string();
        }

        self.maybe_fire_demo_crt(dt);

        let Some(gfx) = self.gfx.as_mut() else {
            return;
        };
        let Some(text) = self.text.as_mut() else {
            return;
        };
        let (vw, vh) = gfx.logical_size();
        gfx.scale = self.scale;
        text.scale = self.scale;

        // ---- ambient random FX scheduler ----
        let fx_area = if self.view.modal.is_none() { Some(fx::content_area(vw, vh)) } else { None };
        let _ = self.view.ambient.tick(dt, fx_area, self.time);

        // ---- build the UI ----
        self.dl.clear();
        let info = AppInfo {
            gpu: &self.gpu_label,
            fps: self.fps,
            clock: &self.clock_label,
            admin: self.admin,
        };
        {
            let mut ui = Ui::new(
                text,
                &mut self.dl,
                &self.input,
                (vw, vh),
                dt,
                self.time,
                &mut self.ui_state.focus,
                &mut self.ui_state.anims,
                &mut self.ui_state.edits,
                &mut self.ui_state.scroll_drag,
                &mut self.ui_state.scratch,
            );
            screens::draw(&mut ui, &mut self.view, &info);
            let focus_clicked = ui.focus_clicked;
            drop(ui);
            if self.input.clicked && !focus_clicked && self.view.modal.is_none() {
                self.ui_state.focus = None;
                self.input.preedit = None;
            }
        }

        // IME on only when a text input has focus.
        let ime_should = self.ui_state.focus.is_some();
        if ime_should != self.ime_on {
            window.set_ime_allowed(ime_should);
            self.ime_on = ime_should;
        }

        // ---- consume UI commands (reuse the command buffer across frames) ----
        std::mem::swap(&mut self.view.cmds, &mut self.cmd_buf);
        let mut cmds = std::mem::take(&mut self.cmd_buf);
        for cmd in cmds.drain(..) {
            self.handle_cmd(cmd, &window, event_loop);
        }
        self.cmd_buf = cmds;

        // ---- keep backend selection in sync ----
        if self.backend_selected != self.view.selected {
            self.backend_selected = self.view.selected.clone();
            self.backend.select(self.backend_selected.clone());
        }

        // ---- frame render ----
        let mut bursts: Vec<BurstRequest> = Vec::new();
        while bursts.len() < 2 {
            if let Some(b) = self.burst_queue.pop_front() {
                bursts.push(b);
            } else {
                break;
            }
        }
        let mouse_active = self.input.mouse.0 >= 0.0 && self.input.mouse.1 >= 0.0;
        // Ambient local glitch: strongest currently live glitch event (if any).
        let mut fx2 = [0.0f32; 4];
        let mut fx3 = [0.0f32; 4];
        let mut best_env = 0.0f32;
        for e in &self.view.ambient.events {
            if e.kind == AmbientKind::Glitch {
                let env = e.envelope();
                if env > best_env {
                    best_env = env;
                    fx2 = [e.x - e.w * 0.5, e.y - e.h * 0.5, e.w, e.h];
                    fx3 = [env * (0.5 + 0.5 * env), e.progress(), (e.seed & 0xFFFF) as f32, 0.0];
                }
            }
        }
        // One-shot CRT pulse: title region takes priority over full-window.
        let mut crt = [0.0f32; 4];
        let mut crt_rect = [0.0f32; 4];
        if self.view.crt_title.active() {
            crt = [self.view.crt_title.envelope(), self.view.crt_title.progress(), 0.0, self.view.crt_title.seed];
            crt_rect = self.view.crt_title_rect;
        } else if self.view.crt_sys.active() {
            crt = [self.view.crt_sys.envelope(), self.view.crt_sys.progress(), 1.0, self.view.crt_sys.seed];
            crt_rect = [0.0, 0.0, vw, vh];
        }
        let base_bloom = if std::env::var_os("WSM_NO_BLOOM").is_some() { 0.0 } else { 0.56 };
        let frame = FrameInfo {
            time: self.time,
            dt,
            mouse: [self.input.mouse.0, self.input.mouse.1],
            mouse_active,
            glitch: self.view.glitch,
            fx: [
                screens::title_glitch(self.time),
                self.view.title_fx_w,
                crate::theme::TITLEBAR_H,
                0.0,
            ],
            fx2,
            fx3,
            crt,
            crt_rect,
            bloom: base_bloom,
            dim: 0.0,
            bursts: &bursts,
        };
        let gfx = self.gfx.as_mut().unwrap();
        let text = self.text.as_mut().unwrap();
        if !self.startup_logged {
            self.startup_logged = true;
            let _ = std::fs::create_dir_all(wsm_core::registry::logs_root());
            wsm_core::registry::host_log("_gui", &format!("renderer {} / {} viewport {}x{} scale {}", gfx.info.backend, gfx.info.name, vw, vh, self.scale));
        }
        let mut presented = false;
        match gfx.render(text, &self.dl, &frame) {
            Ok(()) => {
                presented = true;
            }
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                let sz = window.inner_size();
                gfx.resize(sz.width, sz.height, self.scale);
            }
            Err(wgpu::SurfaceError::OutOfMemory) => {
                event_loop.exit();
            }
            Err(_) => {}
        }
        if presented {
            self.frames_presented = self.frames_presented.saturating_add(1);
        }

        // Reveal the window only once real frames are being presented and the first
        // service snapshot is available (small timeout fallback so it can never hang).
        if !self.window_shown && self.screenshot_path.is_none() {
            let waited = self.start.elapsed().as_millis();
            let data_ready = self.snapshot_arrived || waited >= 350;
            let gfx_ready = self.frames_presented >= 2 || waited >= 900;
            if data_ready && gfx_ready {
                self.window_shown = true;
                window.set_visible(true);
                platform::bring_to_front(&window);
                window.focus_window();
            }
        }
        // ---- optional screenshot (used for automated visual verification) ----
        if let Some(path) = self.screenshot_path.as_deref() {
            if !self.screenshot_done && self.frame_count >= 58 {
                self.screenshot_done = true;
                let res = gfx.save_screenshot(text, &self.dl, &frame, path);
                wsm_core::registry::host_log("_gui", &format!("screenshot {:?} -> {:?}", path, res));
                event_loop.exit();
            }
        }

        self.input.end_frame();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("WSM // Neon Service Grid")
            .with_window_icon(platform::app_icon())
            .with_inner_size(LogicalSize::new(1480.0, 920.0))
            .with_min_inner_size(LogicalSize::new(1180.0, 720.0))
            .with_decorations(false)
            .with_resizable(true)
            // Stay hidden until the first frames are on screen: avoids the white
            // default window background flashing during GPU / font initialisation.
            .with_visible(false);
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                platform::show_error_box("WSM", &format!("创建窗口失败：{e}"));
                event_loop.exit();
                return;
            }
        };
        // Centre the window on the primary monitor.
        if let Some(mon) = event_loop.primary_monitor() {
            let ms = mon.size();
            let ws = window.outer_size();
            let x = (ms.width.saturating_sub(ws.width) / 2) as i32;
            let y = (ms.height.saturating_sub(ws.height) / 2) as i32;
            window.set_outer_position(winit::dpi::PhysicalPosition::new(x.max(0), y.max(0)));
        }
        self.scale = window.scale_factor() as f32;
        platform::set_hit_scale(self.scale);
        let hwnd = platform::hwnd_from_window(&window);
        platform::install_hittest(hwnd);
        match Gfx::new(window.clone()) {
            Ok((gfx, text)) => {
                self.gpu_label = format!("GPU {} // {}", gfx.info.backend, gfx.info.name);
                self.gfx = Some(gfx);
                self.text = Some(text);
            }
            Err(e) => {
                platform::show_error_box(
                    "WSM // 渲染初始化失败",
                    &format!("{e}\n\n请确认显卡驱动支持 DirectX 12 / Vulkan。"),
                );
                event_loop.exit();
                return;
            }
        }
        self.window = Some(window);
        self.last_frame = Instant::now();
        self.start = Instant::now();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    if let Some(gfx) = self.gfx.as_mut() {
                        gfx.resize(size.width, size.height, self.scale);
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.scale = scale_factor as f32;
                platform::set_hit_scale(self.scale);
                if let (Some(gfx), Some(window)) = (self.gfx.as_mut(), self.window.as_ref()) {
                    let sz = window.inner_size();
                    gfx.resize(sz.width, sz.height, self.scale);
                }
            }
            WindowEvent::CursorMoved { position, .. } => self.on_cursor_moved(position),
            WindowEvent::CursorLeft { .. } => self.on_cursor_left(),
            WindowEvent::MouseInput { state, button, .. } => self.on_mouse_input(state, button),
            WindowEvent::MouseWheel { delta, .. } => self.on_mouse_wheel(delta),
            WindowEvent::ModifiersChanged(m) => self.on_modifiers_changed(m.state()),
            WindowEvent::KeyboardInput { event, .. } => self.on_keyboard_input(event),
            WindowEvent::Ime(ime) => self.on_ime(ime),
            WindowEvent::Focused(focused) => self.on_focus_changed(focused),
            WindowEvent::RedrawRequested => {
                self.draw_frame(event_loop);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // While the window is still hidden, Windows suppresses WM_PAINT so no
        // RedrawRequested arrives. Drive the first frames ourselves until the
        // window has been revealed (or the screenshot has been taken).
        if self.window.is_some() && !self.window_shown {
            event_loop.set_control_flow(ControlFlow::Poll);
            self.draw_frame(event_loop);
            return;
        }
        let minimized = self.window.as_ref().and_then(|w| w.is_minimized()).unwrap_or(false);
        if minimized {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + std::time::Duration::from_millis(60)));
        } else {
            event_loop.set_control_flow(ControlFlow::Poll);
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }
}
