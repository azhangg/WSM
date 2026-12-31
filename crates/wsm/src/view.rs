//! UI state (View) shared between the screens and the app orchestrator.
#![allow(dead_code)]

use std::collections::VecDeque;

use wsm_core::model::*;
use wsm_core::registry;

use crate::backend::{BackendAction, DetailMsg};
use crate::fx;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Running,
    Stopped,
    Hosted,
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "全部",
            Filter::Running => "运行中",
            Filter::Stopped => "已停止",
            Filter::Hosted => "宿主服务",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastKind {
    Ok,
    Err,
    Info,
}

pub struct Toast {
    pub kind: ToastKind,
    pub text: String,
    pub ttl: f32,
}

#[derive(Clone, Debug)]
pub enum UiCmd {
    Action(BackendAction),
    Refresh,
    Burst { x: f32, y: f32, count: u32, color: f32, power: f32, radius: f32 },
    Glitch(f32),
    Copy(String),
    OpenFolder(String),
    Toast(ToastKind, String),
    WindowMinimize,
    WindowMaximize,
    WindowClose,
    /// Open the native executable picker (runs on a worker thread).
    PickExe,
}

pub struct ConfirmDraft {
    pub title: String,
    pub message: String,
    pub detail: String,
    pub confirm_label: String,
    pub danger: bool,
    pub action: ConfirmAction,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Clone)]
pub enum ConfirmAction {
    Uninstall { name: String, purge_logs: bool },
    Stop { name: String },
}

pub struct InstallDraft {
    pub step: usize,
    pub name: String,
    pub display: String,
    pub desc: String,
    pub exe: String,
    pub args: String,
    pub dir: String,
    pub env_text: String,
    pub start_kind: StartKind,
    pub delayed: bool,
    pub account_custom: bool,
    pub account: String,
    pub password: String,
    pub exit_default: ExitAction,
    pub throttle: String,
    pub restart_delay: String,
    pub backoff: bool,
    pub backoff_factor: u32,
    pub backoff_max: String,
    pub backoff_reset: String,
    pub stdout: String,
    pub stderr: String,
    pub rotate: bool,
    pub rotate_online: bool,
    pub timestamps: bool,
    pub rotate_mb: String,
    pub rotate_keep: String,
    pub start_now: bool,
    pub display_dirty: bool,
    pub paths_dirty: bool,
    pub error: Option<String>,
    pub busy: bool,
}

impl InstallDraft {
    pub fn new() -> Self {
        let base = HostConfig::defaults_for("");
        Self {
            step: 0,
            name: String::new(),
            display: String::new(),
            desc: String::new(),
            exe: String::new(),
            args: String::new(),
            dir: String::new(),
            env_text: String::new(),
            start_kind: StartKind::Auto,
            delayed: false,
            account_custom: false,
            account: String::new(),
            password: String::new(),
            exit_default: ExitAction::Restart,
            throttle: "1500".into(),
            restart_delay: "1500".into(),
            backoff: base.backoff,
            backoff_factor: base.backoff_factor,
            backoff_max: base.backoff_max_ms.to_string(),
            backoff_reset: (base.backoff_reset_ms / 1000).to_string(),
            stdout: String::new(),
            stderr: String::new(),
            rotate: true,
            rotate_online: true,
            timestamps: true,
            rotate_mb: (base.rotate_bytes / (1024 * 1024)).to_string(),
            rotate_keep: base.rotate_keep.to_string(),
            start_now: true,
            display_dirty: false,
            paths_dirty: false,
            error: None,
            busy: false,
        }
    }

    /// Keep auto-derived fields in sync with the service name.
    pub fn sync_name(&mut self) {
        if !self.display_dirty {
            self.display = self.name.clone();
        }
        if !self.paths_dirty {
            let dir = registry::log_dir(self.name.trim());
            self.stdout = dir.join("stdout.log").to_string_lossy().into_owned();
            self.stderr = dir.join("stderr.log").to_string_lossy().into_owned();
        }
    }

    pub fn validate_step(&mut self, step: usize, existing: &[ServiceEntry]) -> bool {
        self.error = None;
        match step {
            0 => {
                if let Err(e) = wsm_core::scm::validate_service_name(&self.name) {
                    self.error = Some(e.message);
                    return false;
                }
                if existing.iter().any(|s| s.name.eq_ignore_ascii_case(self.name.trim())) {
                    self.error = Some(format!("服务 {} 已存在，请更换服务名", self.name.trim()));
                    return false;
                }
                if self.exe.trim().is_empty() {
                    self.error = Some("请选择要托管的可执行文件".into());
                    return false;
                }
                if !std::path::Path::new(self.exe.trim()).exists() {
                    self.error = Some(format!("可执行文件不存在：{}", self.exe.trim()));
                    return false;
                }
                if self.account_custom && self.account.trim().is_empty() {
                    self.error = Some("自定义账户需要填写用户名".into());
                    return false;
                }
                if let Err(e) = parse_env_text(&self.env_text) {
                    self.error = Some(e);
                    return false;
                }
                true
            }
            1 => {
                if self.throttle.trim().parse::<u32>().is_err() {
                    self.error = Some("节流窗口必须是整数（毫秒）".into());
                    return false;
                }
                if self.restart_delay.trim().parse::<u32>().is_err() {
                    self.error = Some("初始重启延迟必须是整数（毫秒）".into());
                    return false;
                }
                if !(2..=10).contains(&self.backoff_factor) {
                    self.error = Some("退避倍率需在 2 到 10 之间".into());
                    return false;
                }
                if self.backoff_max.trim().parse::<u32>().is_err() {
                    self.error = Some("退避上限必须是整数（毫秒）".into());
                    return false;
                }
                if self.backoff_reset.trim().parse::<u32>().is_err() {
                    self.error = Some("稳定重置时长必须是整数（秒）".into());
                    return false;
                }
                if let Err(e) = parse_env_text(&self.env_text) {
                    self.error = Some(e);
                    return false;
                }
                if self.rotate && self.rotate_mb.trim().parse::<u32>().is_err() {
                    self.error = Some("轮转大小必须是整数（MB）".into());
                    return false;
                }
                if self.rotate && self.rotate_keep.trim().parse::<u32>().is_err() {
                    self.error = Some("保留份数必须是整数".into());
                    return false;
                }
                true
            }
            _ => true,
        }
    }

    pub fn build_spec(&self) -> Result<InstallSpec, String> {
        let throttle = self.throttle.trim().parse::<u32>().map_err(|_| "节流窗口必须是整数".to_string())?;
        let restart_delay = self.restart_delay.trim().parse::<u32>().map_err(|_| "初始重启延迟必须是整数".to_string())?;
        let backoff_max = self.backoff_max.trim().parse::<u32>().map_err(|_| "退避上限必须是整数（毫秒）".to_string())?;
        let backoff_reset = self.backoff_reset.trim().parse::<u32>().map_err(|_| "稳定重置时长必须是整数（秒）".to_string())?;
        let env = parse_env_text(&self.env_text)?;
        let rotate_mb = self.rotate_mb.trim().parse::<u64>().unwrap_or(4);
        let rotate_keep = self.rotate_keep.trim().parse::<u32>().unwrap_or(5);
        let name = self.name.trim().to_string();
        let mut cfg = HostConfig::defaults_for(&name);
        cfg.app_path = self.exe.trim().to_string();
        cfg.app_args = self.args.trim().to_string();
        cfg.app_dir = self.dir.trim().to_string();
        cfg.env = env;
        cfg.exit_default = self.exit_default;
        cfg.throttle_ms = throttle;
        cfg.restart_delay_ms = restart_delay;
        cfg.backoff = self.backoff;
        cfg.backoff_factor = self.backoff_factor.clamp(2, 10);
        cfg.backoff_max_ms = backoff_max;
        cfg.backoff_reset_ms = backoff_reset.saturating_mul(1000).max(1000);
        cfg.stdout_path = self.stdout.trim().to_string();
        cfg.stderr_path = self.stderr.trim().to_string();
        cfg.rotate = self.rotate;
        cfg.rotate_online = self.rotate_online;
        cfg.log_timestamps = self.timestamps;
        cfg.rotate_bytes = rotate_mb.max(1) * 1024 * 1024;
        cfg.rotate_keep = rotate_keep;
        Ok(InstallSpec {
            name,
            display_name: self.display.trim().to_string(),
            description: self.desc.trim().to_string(),
            start_kind: self.start_kind,
            delayed_auto: self.delayed && self.start_kind == StartKind::Auto,
            account: if self.account_custom { self.account.trim().to_string() } else { String::new() },
            password: if self.account_custom { self.password.clone() } else { String::new() },
            config: cfg,
        })
    }
}

pub struct EditDraft {
    pub name: String,
    pub display: String,
    pub description: String,
    pub start_kind: StartKind,
    pub delayed: bool,
    pub account_custom: bool,
    pub account: String,
    pub password: String,
    pub deps: String,
    pub error: Option<String>,
    pub busy: bool,
}

impl EditDraft {
    pub fn from_detail(d: &ServiceDetail) -> Self {
        let account_custom = !d.account.is_empty()
            && !d.account.eq_ignore_ascii_case("LocalSystem")
            && !d.account.eq_ignore_ascii_case("LocalService")
            && !d.account.eq_ignore_ascii_case("NetworkService");
        Self {
            name: d.name.clone(),
            display: d.display_name.clone(),
            description: d.description.clone(),
            start_kind: d.start_kind,
            delayed: d.delayed_auto,
            account_custom,
            account: if account_custom { d.account.clone() } else { String::new() },
            password: String::new(),
            deps: d.dependencies.join(", "),
            error: None,
            busy: false,
        }
    }
    pub fn to_edit(&self) -> GenericEdit {
        let deps: Vec<String> = self
            .deps
            .split(|c| c == ',' || c == '，' || c == ';' || c == '；' || c == ' ')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        GenericEdit {
            name: self.name.clone(),
            display_name: self.display.trim().to_string(),
            description: self.description.trim().to_string(),
            start_kind: self.start_kind,
            delayed_auto: self.delayed && self.start_kind == StartKind::Auto,
            account: if self.account_custom { self.account.trim().to_string() } else { String::new() },
            password: self.password.clone(),
            dependencies: deps,
            keep_account: false,
        }
    }
}

pub enum Modal {
    Install(InstallDraft),
    Edit(EditDraft),
    Confirm(ConfirmDraft),
}

impl Modal {
    pub fn is_busy(&self) -> bool {
        match self {
            Modal::Install(d) => d.busy,
            Modal::Edit(d) => d.busy,
            Modal::Confirm(d) => d.busy,
        }
    }
    pub fn set_error(&mut self, msg: String) {
        match self {
            Modal::Install(d) => {
                d.busy = false;
                d.error = Some(msg);
            }
            Modal::Edit(d) => {
                d.busy = false;
                d.error = Some(msg);
            }
            Modal::Confirm(d) => {
                d.busy = false;
                d.error = Some(msg);
            }
        }
    }
}

/// Editable form mirror of HostConfig (numeric fields kept as strings).
#[derive(Clone)]
pub struct CfgForm {
    pub app_path: String,
    pub app_args: String,
    pub app_dir: String,
    pub env_text: String,
    pub priority: u32,
    pub affinity: String,
    pub exit_default: ExitAction,
    pub exit_overrides: String,
    pub throttle: String,
    pub restart_delay: String,
    pub backoff: bool,
    pub backoff_factor: u32,
    pub backoff_max: String,
    pub backoff_reset: String,
    pub stop_console: bool,
    pub stop_window: bool,
    pub stop_thread: bool,
    pub stop_terminate: bool,
    pub stop_console_ms: String,
    pub stop_window_ms: String,
    pub stop_thread_ms: String,
    pub stdout: String,
    pub stderr: String,
    pub stdin: String,
    pub rotate: bool,
    pub rotate_online: bool,
    pub rotate_seconds: String,
    pub rotate_mb: String,
    pub rotate_keep: String,
    pub timestamps: bool,
    pub hook_pre_start: String,
    pub hook_post_start: String,
    pub hook_pre_stop: String,
    pub hook_post_stop: String,
}

impl CfgForm {
    pub fn from_config(c: &HostConfig) -> Self {
        let exit_overrides = c
            .exit_overrides
            .iter()
            .map(|(code, a)| format!("{code}={}", a.tag().to_lowercase()))
            .collect::<Vec<_>>()
            .join(";");
        Self {
            app_path: c.app_path.clone(),
            app_args: c.app_args.clone(),
            app_dir: c.app_dir.clone(),
            env_text: format_env_text(&c.env),
            priority: c.priority.min(5),
            affinity: if c.affinity_mask == 0 { String::new() } else { format!("{:X}", c.affinity_mask) },
            exit_default: c.exit_default,
            exit_overrides,
            throttle: c.throttle_ms.to_string(),
            restart_delay: c.restart_delay_ms.to_string(),
            backoff: c.backoff,
            backoff_factor: c.backoff_factor.clamp(2, 10),
            backoff_max: c.backoff_max_ms.to_string(),
            backoff_reset: (c.backoff_reset_ms / 1000).max(1).to_string(),
            stop_console: c.stop_console,
            stop_window: c.stop_window,
            stop_thread: c.stop_thread,
            stop_terminate: c.stop_terminate,
            stop_console_ms: c.stop_console_ms.to_string(),
            stop_window_ms: c.stop_window_ms.to_string(),
            stop_thread_ms: c.stop_thread_ms.to_string(),
            stdout: c.stdout_path.clone(),
            stderr: c.stderr_path.clone(),
            stdin: c.stdin_path.clone(),
            rotate: c.rotate,
            rotate_online: c.rotate_online,
            rotate_seconds: c.rotate_seconds.to_string(),
            rotate_mb: (c.rotate_bytes / (1024 * 1024)).max(if c.rotate_bytes > 0 { 1 } else { 0 }).to_string(),
            rotate_keep: c.rotate_keep.to_string(),
            timestamps: c.log_timestamps,
            hook_pre_start: c.hooks.pre_start.clone(),
            hook_post_start: c.hooks.post_start.clone(),
            hook_pre_stop: c.hooks.pre_stop.clone(),
            hook_post_stop: c.hooks.post_stop.clone(),
        }
    }

    pub fn to_config(&self, base: &HostConfig) -> Result<HostConfig, String> {
        let parse_u32 = |v: &str, what: &str| -> Result<u32, String> {
            v.trim().parse::<u32>().map_err(|_| format!("{what} 必须是 0 到 4294967295 的整数"))
        };
        if self.app_path.trim().is_empty() {
            return Err("可执行文件路径不能为空".into());
        }
        let mut c = base.clone();
        c.app_path = self.app_path.trim().to_string();
        c.app_args = self.app_args.trim().to_string();
        c.app_dir = self.app_dir.trim().to_string();
        c.env = parse_env_text(&self.env_text)?;
        c.priority = self.priority.min(5);
        let aff = self.affinity.trim().trim_start_matches("0x").trim_start_matches("0X");
        c.affinity_mask = if aff.is_empty() {
            0
        } else {
            u64::from_str_radix(aff, 16).map_err(|_| "CPU 亲和掩码需为十六进制（如 F 或 3）".to_string())?
        };
        c.exit_default = self.exit_default;
        let mut overrides = Vec::new();
        for part in self.exit_overrides.split(|ch| ch == ';' || ch == '；' || ch == ',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let (code, act) = part
                .split_once('=')
                .ok_or_else(|| format!("退出码规则 “{part}” 需要 退出码=动作 格式"))?;
            let code: u32 = code.trim().parse().map_err(|_| format!("无效退出码: {code}"))?;
            let act = ExitAction::from_tag(act).ok_or_else(|| format!("无效退出动作: {act}（restart/ignore/exit）"))?;
            overrides.push((code, act));
        }
        c.exit_overrides = overrides;
        c.throttle_ms = parse_u32(&self.throttle, "节流窗口")?;
        c.restart_delay_ms = parse_u32(&self.restart_delay, "初始重启延迟")?;
        if !(2..=10).contains(&self.backoff_factor) {
            return Err("退避倍率需在 2 到 10 之间".into());
        }
        c.backoff = self.backoff;
        c.backoff_factor = self.backoff_factor;
        c.backoff_max_ms = parse_u32(&self.backoff_max, "退避上限")?;
        let reset_secs = parse_u32(&self.backoff_reset, "稳定重置时长(秒)")?;
        c.backoff_reset_ms = reset_secs.saturating_mul(1000).max(1000);
        c.stop_console = self.stop_console;
        c.stop_window = self.stop_window;
        c.stop_thread = self.stop_thread;
        c.stop_terminate = self.stop_terminate;
        if !(c.stop_console || c.stop_window || c.stop_thread || c.stop_terminate) {
            return Err("至少需要启用一种停止方式".into());
        }
        c.stop_console_ms = parse_u32(&self.stop_console_ms, "控制台超时")?.max(100);
        c.stop_window_ms = parse_u32(&self.stop_window_ms, "窗口超时")?.max(100);
        c.stop_thread_ms = parse_u32(&self.stop_thread_ms, "线程超时")?.max(100);
        c.stdout_path = self.stdout.trim().to_string();
        c.stderr_path = self.stderr.trim().to_string();
        c.stdin_path = self.stdin.trim().to_string();
        c.rotate = self.rotate;
        c.rotate_online = self.rotate_online;
        c.rotate_seconds = parse_u32(&self.rotate_seconds, "定时轮转秒数")? as u64;
        let mb = parse_u32(&self.rotate_mb, "轮转大小(MB)")?;
        c.rotate_bytes = mb as u64 * 1024 * 1024;
        c.rotate_keep = parse_u32(&self.rotate_keep, "保留份数")?;
        c.log_timestamps = self.timestamps;
        c.hooks.pre_start = self.hook_pre_start.trim().to_string();
        c.hooks.post_start = self.hook_post_start.trim().to_string();
        c.hooks.pre_stop = self.hook_pre_stop.trim().to_string();
        c.hooks.post_stop = self.hook_post_stop.trim().to_string();
        Ok(c)
    }
}

pub struct View {
    // backend data
    pub services: Vec<ServiceEntry>,
    pub visible: Vec<usize>,
    pub detail: Option<ServiceDetail>,
    pub detail_name: Option<String>,
    pub log_out: Vec<String>,
    pub log_err: Vec<String>,
    pub log_host: Vec<String>,
    pub backend_online: bool,
    pub admin: bool,
    // selection & sidebar
    pub selected: Option<String>,
    pub search: String,
    pub filter: Filter,
    pub sidebar_scroll: f32,
    pub scroll_to_selected: bool,
    pub hover_row: Option<usize>,
    // detail tabs
    pub tab: usize,
    pub tab_anim: f32,
    pub content_scroll: [f32; 3],
    pub content_h: [f32; 3],
    pub scroll_tab: usize,
    pub log_stream: u8,
    pub log_search: String,
    pub log_autoscroll: bool,
    pub log_scroll: f32,
    pub log_h: f32,
    // config draft
    pub cfg_form: Option<CfgForm>,
    pub cfg_for: Option<String>,
    pub cfg_dirty: bool,
    pub cfg_error: Option<String>,
    pub cfg_base: Option<HostConfig>,
    // telemetry history
    pub cpu_hist: VecDeque<f32>,
    pub mem_hist: VecDeque<f32>,
    pub cpu_hist_for: Option<String>,
    // modals / toasts
    pub modal: Option<Modal>,
    /// True while the native executable picker is open on its worker thread.
    pub file_dialog_open: bool,
    pub toasts: Vec<Toast>,
    // transient commands for the app
    pub cmds: Vec<UiCmd>,
    // visual state
    pub glitch: f32,
    /// Width (logical px) of the title-bar brand block covered by the pixel-glitch pulse.
    pub title_fx_w: f32,
    pub dim: f32,
    pub dim_target: f32,
    pub last_burst: (f32, f32, f32, f32), // x, y, w, h of the last clicked control
    pub prev_visible_count: usize,
    pub scroll_selected_pulse: f32,
    /// Random ambient FX scheduler (non-CRT effects only).
    pub ambient: fx::AmbientState,
    /// Key of the currently displayed big title, used to fire a one-shot CRT
    /// pulse only when the title actually changes.
    pub title_key: String,
    pub crt_title: fx::CrtPulse,
    pub crt_title_rect: [f32; 4],
    pub crt_sys: fx::CrtPulse,
    /// Transient additive bloom boost (decays back to zero).
    pub bloom_pulse: f32,
    /// Tracks modal open/close transitions to fire a one-shot CRT pulse.
    pub modal_was_open: bool,
}

impl View {
    pub fn new(admin: bool) -> Self {
        Self {
            services: Vec::new(),
            visible: Vec::new(),
            detail: None,
            detail_name: None,
            log_out: Vec::new(),
            log_err: Vec::new(),
            log_host: Vec::new(),
            backend_online: true,
            admin,
            selected: None,
            search: String::new(),
            filter: Filter::All,
            sidebar_scroll: 0.0,
            scroll_to_selected: false,
            hover_row: None,
            tab: 0,
            tab_anim: 0.0,
            content_scroll: [0.0; 3],
            content_h: [0.0; 3],
            scroll_tab: 0,
            log_stream: 0,
            log_search: String::new(),
            log_autoscroll: true,
            log_scroll: 0.0,
            log_h: 0.0,
            cfg_form: None,
            cfg_for: None,
            cfg_dirty: false,
            cfg_error: None,
            cfg_base: None,
            cpu_hist: VecDeque::new(),
            mem_hist: VecDeque::new(),
            cpu_hist_for: None,
            modal: None,
            file_dialog_open: false,
            toasts: Vec::new(),
            cmds: Vec::new(),
            glitch: 0.0,
            title_fx_w: 420.0,
            dim: 0.0,
            dim_target: 0.0,
            last_burst: (0.0, 0.0, 0.0, 0.0),
            prev_visible_count: 0,
            scroll_selected_pulse: 0.0,
            ambient: fx::AmbientState::new(fx::seed_from_time()),
            title_key: String::new(),
            crt_title: fx::CrtPulse::default(),
            crt_title_rect: [0.0; 4],
            crt_sys: fx::CrtPulse::default(),
            bloom_pulse: 0.0,
            modal_was_open: false,
        }
    }

    /// One-shot CRT pulse over the big title region (only when the title changes).
    pub fn note_title(&mut self, key: &str, rect: (f32, f32, f32, f32), seed: f32) {
        let r = [rect.0, rect.1, rect.2, rect.3];
        if self.title_key != key {
            self.title_key = key.to_string();
            self.crt_title_rect = r;
            self.crt_title.trigger(0.44, 0.9, seed);
        } else if self.crt_title.active() {
            self.crt_title_rect = r;
        }
    }

    /// One-shot full-window CRT sweep for system events (rapid events merge).
    pub fn trigger_system_crt(&mut self, intensity: f32, seed: f32) {
        self.crt_sys.trigger(0.32, intensity.clamp(0.25, 1.0), seed);
    }

    pub fn recompute_visible(&mut self) {
        let q = self.search.trim().to_lowercase();
        let mut out = Vec::new();
        for (i, s) in self.services.iter().enumerate() {
            let ok_filter = match self.filter {
                Filter::All => true,
                Filter::Running => s.state == STATE_RUNNING || s.state == STATE_PAUSED,
                Filter::Stopped => s.state == STATE_STOPPED,
                Filter::Hosted => s.hosted_hint,
            };
            let ok_search = q.is_empty()
                || s.name.to_lowercase().contains(&q)
                || s.display_name.to_lowercase().contains(&q);
            if ok_filter && ok_search {
                out.push(i);
            }
        }
        self.visible = out;
    }

    pub fn update_snapshot(&mut self, list: Vec<ServiceEntry>) {
        self.services = list;
        self.recompute_visible();
        if let Some(sel) = &self.selected {
            if !self.services.iter().any(|s| &s.name == sel) {
                self.selected = None;
                self.detail = None;
                self.detail_name = None;
                self.cfg_form = None;
                self.cfg_for = None;
                self.cfg_dirty = false;
            }
        }
    }

    /// Select a service (or clear the selection). The caller notifies the backend.
    pub fn select(&mut self, name: Option<String>) {
        if self.selected == name {
            return;
        }
        self.selected = name.clone();
        self.detail = None;
        self.detail_name = None;
        self.tab = 0;
        self.tab_anim = 0.0;
        self.content_scroll = [0.0; 3];
        self.content_h = [0.0; 3];
        self.cfg_form = None;
        self.cfg_for = None;
        self.cfg_dirty = false;
        self.cfg_error = None;
        self.cpu_hist.clear();
        self.mem_hist.clear();
        self.cpu_hist_for = name.clone();
        self.log_scroll = 0.0;
        self.log_search.clear();
        self.log_stream = 0;
        self.log_autoscroll = true;
        self.scroll_to_selected = true;
    }

    pub fn update_detail(&mut self, msg: DetailMsg) {
        if self.selected.as_deref() != Some(msg.detail.name.as_str()) {
            return;
        }
        let name = msg.detail.name.clone();
        if self.cpu_hist_for.as_deref() != Some(name.as_str()) {
            self.cpu_hist.clear();
            self.mem_hist.clear();
            self.cpu_hist_for = Some(name.clone());
        }
        if let Some(st) = &msg.detail.proc_stats {
            self.cpu_hist.push_back(st.cpu_pct);
            self.mem_hist.push_back(st.mem_mb);
            while self.cpu_hist.len() > 90 {
                self.cpu_hist.pop_front();
            }
            while self.mem_hist.len() > 90 {
                self.mem_hist.pop_front();
            }
        }
        self.log_out = msg.log_out;
        self.log_err = msg.log_err;
        self.log_host = msg.log_host;
        self.detail_name = Some(name.clone());
        // Initialise or refresh the config form when not dirty.
        if let Some(cfg) = &msg.detail.config {
            let need_init = self.cfg_for.as_deref() != Some(name.as_str()) || self.cfg_form.is_none();
            if need_init || (!self.cfg_dirty && self.cfg_base.as_ref() != Some(cfg)) {
                self.cfg_form = Some(CfgForm::from_config(cfg));
                self.cfg_base = Some(cfg.clone());
                self.cfg_for = Some(name);
                if need_init {
                    self.cfg_dirty = false;
                    self.cfg_error = None;
                }
            }
        } else {
            self.cfg_form = None;
            self.cfg_for = None;
            self.cfg_base = None;
            self.cfg_dirty = false;
        }
        self.detail = Some(msg.detail);
    }

    pub fn push_toast(&mut self, kind: ToastKind, text: impl Into<String>) {
        self.toasts.push(Toast {
            kind,
            text: text.into(),
            ttl: 4.6,
        });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    pub fn burst_at(&mut self, r: (f32, f32, f32, f32), count: u32, color: f32, power: f32) {
        self.cmds.push(UiCmd::Burst {
            x: r.0 + r.2 * 0.5,
            y: r.1 + r.3 * 0.5,
            count,
            color,
            power,
            radius: (r.2.min(r.3) * 0.28).clamp(3.0, 14.0),
        });
    }

    pub fn close_modal(&mut self) {
        self.modal = None;
    }

    /// Apply the result of the native executable picker to the install wizard.
    /// A `None` (cancelled dialog) or a different modal leaves everything untouched.
    pub fn apply_exe_pick(&mut self, path: Option<std::path::PathBuf>) {
        if let Some(path) = path {
            if let Some(Modal::Install(d)) = &mut self.modal {
                d.exe = path.to_string_lossy().into_owned();
                if d.dir.trim().is_empty() {
                    if let Some(parent) = path.parent() {
                        d.dir = parent.to_string_lossy().into_owned();
                    }
                }
                d.error = None;
            }
        }
    }

    pub fn tick(&mut self, dt: f32) {
        self.glitch = (self.glitch - dt * 1.9).max(0.0);
        let k = 1.0 - (-dt * 12.0).exp();
        self.dim += (self.dim_target - self.dim) * k;
        for t in self.toasts.iter_mut() {
            t.ttl -= dt;
        }
        self.toasts.retain(|t| t.ttl > 0.0);
        self.tab_anim += (self.tab as f32 - self.tab_anim) * (1.0 - (-dt * 16.0).exp());
        self.scroll_selected_pulse = (self.scroll_selected_pulse - dt * 2.0).max(0.0);
        self.crt_title.tick(dt);
        self.crt_sys.tick(dt);
        self.bloom_pulse *= (-dt * 2.6).exp();
        if self.bloom_pulse < 0.001 {
            self.bloom_pulse = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> HostConfig {
        HostConfig::defaults_for("Demo")
    }

    #[test]
    fn cfg_form_roundtrip() {
        let mut c = base();
        c.app_path = "C:\\app.exe".into();
        c.app_args = "--serve".into();
        c.app_dir = "C:\\work".into();
        c.env = vec![("MODE".into(), "prod".into()), ("PORT".into(), "8080".into())];
        c.priority = 4;
        c.affinity_mask = 0x3;
        c.exit_default = ExitAction::Exit;
        c.exit_overrides = vec![(3, ExitAction::Restart), (1, ExitAction::Ignore)];
        c.throttle_ms = 2500;
        c.restart_delay_ms = 800;
        c.backoff = true;
        c.backoff_factor = 3;
        c.backoff_max_ms = 120_000;
        c.backoff_reset_ms = 45_000;
        c.stop_window = false;
        c.stop_thread = false;
        c.stop_console_ms = 1200;
        c.hooks.pre_start = "echo hi".into();
        c.rotate = true;
        c.rotate_bytes = 8 * 1024 * 1024;
        c.rotate_keep = 9;
        c.rotate_seconds = 3600;
        let form = CfgForm::from_config(&c);
        let back = form.to_config(&c).expect("roundtrip must succeed");
        assert_eq!(c, back);
    }

    #[test]
    fn cfg_form_rejects_bad_input() {
        let c = base();
        // Environment variable problems.
        let mut form = CfgForm::from_config(&c);
        form.env_text = "=value".into();
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.env_text = "NO_EQUALS".into();
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.env_text = "DUP=1\ndup=2".into();
        assert!(form.to_config(&c).is_err());
        // A blank row is ignored, a valid row with '=' in the value is kept.
        let mut c_ok = base();
        c_ok.app_path = "C:\\app.exe".into();
        let mut form = CfgForm::from_config(&c_ok);
        form.env_text = "  URL=http://a?x=1  \n\n# comment\n  ".into();
        assert_eq!(
            form.to_config(&c_ok).unwrap().env,
            vec![("URL".to_string(), "http://a?x=1".to_string())]
        );
        // Backoff validation.
        let mut form = CfgForm::from_config(&c);
        form.backoff_factor = 1;
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.backoff_factor = 11;
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.backoff_max = "x".into();
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.backoff_reset = "x".into();
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.affinity = "ZZ".into();
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.stop_console = false;
        form.stop_window = false;
        form.stop_thread = false;
        form.stop_terminate = false;
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.exit_overrides = "5=bogus".into();
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.throttle = "abc".into();
        assert!(form.to_config(&c).is_err());
        let mut form = CfgForm::from_config(&c);
        form.app_path = "  ".into();
        assert!(form.to_config(&c).is_err());
    }

    #[test]
    fn install_draft_builds_spec() {
        let mut d = InstallDraft::new();
        d.name = "DemoSvc".into();
        d.sync_name();
        assert_eq!(d.display, "DemoSvc");
        assert!(d.stdout.ends_with("logs\\DemoSvc\\stdout.log"));
        assert!(d.stderr.ends_with("logs\\DemoSvc\\stderr.log"));
        d.exe = "C:\\app.exe".into();
        d.args = "--serve".into();
        d.exit_default = ExitAction::Ignore;
        d.throttle = "2000".into();
        d.restart_delay = "700".into();
        d.env_text = "MODE=prod\n\n# ignored\n  ".into();
        d.backoff = true;
        d.backoff_factor = 3;
        d.backoff_max = "120000".into();
        d.backoff_reset = "90".into();
        d.rotate_mb = "8".into();
        d.rotate_keep = "3".into();
        d.start_kind = StartKind::Auto;
        d.delayed = true;
        let spec = d.build_spec().expect("spec");
        assert_eq!(spec.name, "DemoSvc");
        assert_eq!(spec.display_name, "DemoSvc");
        assert!(spec.delayed_auto);
        assert_eq!(spec.config.throttle_ms, 2000);
        assert_eq!(spec.config.restart_delay_ms, 700);
        assert_eq!(spec.config.env, vec![("MODE".to_string(), "prod".to_string())]);
        assert!(spec.config.backoff);
        assert_eq!(spec.config.backoff_factor, 3);
        assert_eq!(spec.config.backoff_max_ms, 120_000);
        assert_eq!(spec.config.backoff_reset_ms, 90_000);
        assert_eq!(spec.config.rotate_bytes, 8 * 1024 * 1024);
        assert_eq!(spec.config.rotate_keep, 3);
        assert_eq!(spec.config.exit_default, ExitAction::Ignore);
        // Manual start never carries the delayed flag.
        d.start_kind = StartKind::Manual;
        assert!(!d.build_spec().unwrap().delayed_auto);
        // Validation failures.
        d.throttle = "x".into();
        assert!(d.build_spec().is_err());
        d.throttle = "2000".into();
        d.env_text = "BAD LINE WITHOUT EQUALS".into();
        assert!(d.build_spec().is_err());
        d.env_text.clear();
        d.backoff_max = "x".into();
        assert!(d.build_spec().is_err());
        d.backoff_max = "60000".into();
        d.backoff_reset = "x".into();
        assert!(d.build_spec().is_err());
    }

    #[test]
    fn exe_pick_updates_install_draft_only() {
        let mut v = View::new(true);
        // No modal: nothing happens.
        v.apply_exe_pick(Some(std::path::PathBuf::from("C:\\tools\\app.exe")));
        assert!(v.modal.is_none());
        // Install modal: path and (empty) working dir are filled, error cleared.
        let mut d = InstallDraft::new();
        d.name = "Demo".into();
        d.error = Some("旧错误".into());
        v.modal = Some(Modal::Install(d));
        v.apply_exe_pick(None);
        if let Some(Modal::Install(d)) = &v.modal {
            assert!(d.exe.is_empty());
            assert!(d.error.is_some());
        } else {
            panic!("modal should stay install");
        }
        v.apply_exe_pick(Some(std::path::PathBuf::from("C:\\tools\\app.exe")));
        if let Some(Modal::Install(d)) = &v.modal {
            assert_eq!(d.exe, "C:\\tools\\app.exe");
            assert_eq!(d.dir, "C:\\tools");
            assert!(d.error.is_none());
        } else {
            panic!("modal should stay install");
        }
        // An existing working directory is preserved.
        if let Some(Modal::Install(d)) = &mut v.modal {
            d.dir = "D:\\work".into();
        }
        v.apply_exe_pick(Some(std::path::PathBuf::from("D:\\other\\tool.exe")));
        if let Some(Modal::Install(d)) = &v.modal {
            assert_eq!(d.exe, "D:\\other\\tool.exe");
            assert_eq!(d.dir, "D:\\work");
        } else {
            panic!("modal should stay install");
        }
        // A different modal type is left untouched.
        let mut detail = ServiceDetail::default();
        detail.name = "Demo".into();
        v.modal = Some(Modal::Edit(EditDraft::from_detail(&detail)));
        v.apply_exe_pick(Some(std::path::PathBuf::from("C:\\tools\\app.exe")));
        assert!(matches!(v.modal, Some(Modal::Edit(_))));
    }

    #[test]
    fn edit_draft_parses_dependencies() {
        let mut detail = ServiceDetail::default();
        detail.name = "Demo".into();
        detail.display_name = "Demo".into();
        detail.account = "LocalSystem".into();
        detail.dependencies = vec!["Tcpip".into(), "Dnscache".into()];
        let mut e = EditDraft::from_detail(&detail);
        assert_eq!(e.deps, "Tcpip, Dnscache");
        e.deps = "Tcpip,  Dnscache；RpcSs".into();
        let edit = e.to_edit();
        assert_eq!(edit.dependencies, vec!["Tcpip", "Dnscache", "RpcSs"]);
        assert!(edit.account.is_empty());
        assert!(!edit.keep_account);
    }
}
