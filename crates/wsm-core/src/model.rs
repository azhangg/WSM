use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// SCM constants (kept local so the UI does not need windows-sys)
// ---------------------------------------------------------------------------
pub const STATE_STOPPED: u32 = 1;
pub const STATE_START_PENDING: u32 = 2;
pub const STATE_STOP_PENDING: u32 = 3;
pub const STATE_RUNNING: u32 = 4;
pub const STATE_CONTINUE_PENDING: u32 = 5;
pub const STATE_PAUSE_PENDING: u32 = 6;
pub const STATE_PAUSED: u32 = 7;

pub const ACCEPT_STOP: u32 = 0x0001;
pub const ACCEPT_PAUSE_CONTINUE: u32 = 0x0002;

/// Startup type of a Windows service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartKind {
    Boot,
    System,
    Auto,
    Manual,
    Disabled,
}

impl StartKind {
    pub fn code(self) -> u32 {
        match self {
            StartKind::Boot => 0,
            StartKind::System => 1,
            StartKind::Auto => 2,
            StartKind::Manual => 3,
            StartKind::Disabled => 4,
        }
    }

    pub fn from_code(code: u32) -> Self {
        match code {
            0 => StartKind::Boot,
            1 => StartKind::System,
            2 => StartKind::Auto,
            3 => StartKind::Manual,
            _ => StartKind::Disabled,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            StartKind::Boot => "引导启动",
            StartKind::System => "系统启动",
            StartKind::Auto => "自动",
            StartKind::Manual => "手动",
            StartKind::Disabled => "禁用",
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            StartKind::Boot => "BOOT",
            StartKind::System => "SYS",
            StartKind::Auto => "AUTO",
            StartKind::Manual => "DEMAND",
            StartKind::Disabled => "OFF",
        }
    }
}

/// A row in the service list, refreshed by polling the SCM.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ServiceEntry {
    pub name: String,
    pub display_name: String,
    pub state: u32,
    pub pid: u32,
    pub controls_accepted: u32,
    pub hosted_hint: bool,
}

impl ServiceEntry {
    pub fn is_running(&self) -> bool {
        self.state == STATE_RUNNING
    }
    pub fn is_stopped(&self) -> bool {
        self.state == STATE_STOPPED
    }
    pub fn is_pending(&self) -> bool {
        matches!(
            self.state,
            STATE_START_PENDING | STATE_STOP_PENDING | STATE_CONTINUE_PENDING | STATE_PAUSE_PENDING
        )
    }
    pub fn can_pause(&self) -> bool {
        self.state == STATE_RUNNING && (self.controls_accepted & ACCEPT_PAUSE_CONTINUE) != 0
    }
    pub fn can_continue(&self) -> bool {
        self.state == STATE_PAUSED
    }
}

/// State kinds reported by the WSM service host in its state file.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RunState {
    pub host_pid: u32,
    pub app_pid: u32,
    pub host_started_unix_ms: u64,
    pub app_started_unix_ms: u64,
    pub restarts: u32,
    pub last_exit_code: Option<u32>,
    pub last_exit_unix_ms: Option<u64>,
    /// "starting" | "running" | "restarting" | "stopping" | "stopped" | "spawn_failed"
    pub action: String,
    pub config_error: Option<String>,
    pub throttle_secs: Option<u64>,
}

/// Action taken when the wrapped process exits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExitAction {
    Restart,
    Ignore,
    Exit,
}

impl Default for ExitAction {
    fn default() -> Self {
        ExitAction::Restart
    }
}

impl ExitAction {
    pub fn label(self) -> &'static str {
        match self {
            ExitAction::Restart => "重启",
            ExitAction::Ignore => "忽略",
            ExitAction::Exit => "退出",
        }
    }
    pub fn tag(self) -> &'static str {
        match self {
            ExitAction::Restart => "RESTART",
            ExitAction::Ignore => "IGNORE",
            ExitAction::Exit => "EXIT",
        }
    }
    pub fn from_tag(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "restart" | "r" => Some(ExitAction::Restart),
            "ignore" | "i" => Some(ExitAction::Ignore),
            "exit" | "e" => Some(ExitAction::Exit),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Hooks {
    pub pre_start: String,
    pub post_start: String,
    pub pre_stop: String,
    pub post_stop: String,
}

impl Default for Hooks {
    fn default() -> Self {
        Self::default_hooks()
    }
}

impl Hooks {
    fn default_hooks() -> Self {
        Self {
            pre_start: String::new(),
            post_start: String::new(),
            pre_stop: String::new(),
            post_stop: String::new(),
        }
    }
}

/// NSSM-style wrapper configuration, stored as JSON under
/// `HKLM\SYSTEM\CurrentControlSet\Services\<name>\Parameters\Wsm`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HostConfig {
    pub version: u32,
    pub app_path: String,
    pub app_args: String,
    pub app_dir: String,
    pub env: Vec<(String, String)>,
    /// 0 normal, 1 idle, 2 below normal, 3 above normal, 4 high, 5 realtime
    pub priority: u32,
    /// 0 = all processors
    pub affinity_mask: u64,
    pub exit_default: ExitAction,
    pub exit_overrides: Vec<(u32, ExitAction)>,
    pub throttle_ms: u32,
    pub restart_delay_ms: u32,
    pub stop_console: bool,
    pub stop_window: bool,
    pub stop_thread: bool,
    pub stop_terminate: bool,
    pub stop_console_ms: u32,
    pub stop_window_ms: u32,
    pub stop_thread_ms: u32,
    pub stdout_path: String,
    pub stderr_path: String,
    pub stdin_path: String,
    pub rotate: bool,
    pub rotate_online: bool,
    pub rotate_bytes: u64,
    pub rotate_seconds: u64,
    pub rotate_keep: u32,
    pub log_timestamps: bool,
    pub hooks: Hooks,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self::defaults_for("")
    }
}

impl HostConfig {
    pub fn defaults_for(service: &str) -> Self {
        let log_dir = crate::registry::log_dir(service);
        Self {
            version: 1,
            app_path: String::new(),
            app_args: String::new(),
            app_dir: String::new(),
            env: Vec::new(),
            priority: 0,
            affinity_mask: 0,
            exit_default: ExitAction::Restart,
            exit_overrides: Vec::new(),
            throttle_ms: 1500,
            restart_delay_ms: 1500,
            stop_console: true,
            stop_window: true,
            stop_thread: true,
            stop_terminate: true,
            stop_console_ms: 3000,
            stop_window_ms: 2000,
            stop_thread_ms: 2000,
            stdout_path: log_dir.join("stdout.log").to_string_lossy().into_owned(),
            stderr_path: log_dir.join("stderr.log").to_string_lossy().into_owned(),
            stdin_path: String::new(),
            rotate: true,
            rotate_online: true,
            rotate_bytes: 4 * 1024 * 1024,
            rotate_seconds: 0,
            rotate_keep: 5,
            log_timestamps: true,
            hooks: Hooks::default(),
        }
    }

    pub fn exit_action_for(&self, code: u32) -> ExitAction {
        self.exit_overrides
            .iter()
            .find(|(c, _)| *c == code)
            .map(|(_, a)| *a)
            .unwrap_or(self.exit_default)
    }

    pub fn priority_label(&self) -> &'static str {
        priority_label(self.priority)
    }
}

pub fn priority_label(p: u32) -> &'static str {
    match p {
        1 => "IDLE 空闲",
        2 => "BELOW 低于正常",
        3 => "ABOVE 高于正常",
        4 => "HIGH 高",
        5 => "REALTIME 实时",
        _ => "NORMAL 正常",
    }
}

/// Static SCM configuration of a service plus WSM extensions.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ServiceDetail {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub binary_path: String,
    pub start_kind: StartKind,
    pub delayed_auto: bool,
    pub account: String,
    pub dependencies: Vec<String>,
    pub state: u32,
    pub pid: u32,
    pub exit_code: u32,
    pub controls_accepted: u32,
    pub hosted: bool,
    pub config: Option<HostConfig>,
    pub runtime: Option<RunState>,
    pub proc_stats: Option<ProcStats>,
}

impl Default for StartKind {
    fn default() -> Self {
        StartKind::Manual
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProcStats {
    /// Percent of one core (0..100 * cores) consumed since the previous sample.
    pub cpu_pct: f32,
    pub mem_mb: f32,
}

/// Everything needed to install a new wrapped service from the GUI or CLI.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstallSpec {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub start_kind: StartKind,
    pub delayed_auto: bool,
    pub account: String,
    pub password: String,
    pub config: HostConfig,
}

/// Generic SCM-level edit of an existing service.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GenericEdit {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub start_kind: StartKind,
    pub delayed_auto: bool,
    /// Empty string = keep LocalSystem; a non-empty value switches to that account.
    /// `password` is only used when `account` is non-empty.
    pub account: String,
    pub password: String,
    pub dependencies: Vec<String>,
    /// When true the logon account / password are left untouched.
    pub keep_account: bool,
}

impl RunState {
    pub fn is_active(&self) -> bool {
        matches!(self.action.as_str(), "starting" | "running" | "restarting")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_action_tags_roundtrip() {
        for a in [ExitAction::Restart, ExitAction::Ignore, ExitAction::Exit] {
            assert_eq!(ExitAction::from_tag(a.tag()), Some(a));
            assert_eq!(ExitAction::from_tag(&a.tag().to_lowercase()), Some(a));
        }
        assert_eq!(ExitAction::from_tag("nope"), None);
    }

    #[test]
    fn start_kind_codes_roundtrip() {
        for k in [StartKind::Boot, StartKind::System, StartKind::Auto, StartKind::Manual, StartKind::Disabled] {
            assert_eq!(StartKind::from_code(k.code()), k);
        }
    }

    #[test]
    fn exit_action_overrides_default() {
        let mut c = HostConfig::defaults_for("demo");
        assert_eq!(c.exit_default, ExitAction::Restart);
        assert_eq!(c.exit_action_for(3), ExitAction::Restart);
        c.exit_overrides.push((3, ExitAction::Exit));
        assert_eq!(c.exit_action_for(3), ExitAction::Exit);
        assert_eq!(c.exit_action_for(1), ExitAction::Restart);
        assert!(c.stdout_path.ends_with("stdout.log"));
    }

    #[test]
    fn host_config_json_roundtrip() {
        let mut c = HostConfig::defaults_for("demo");
        c.app_path = "C:\\app.exe".into();
        c.app_args = "--serve".into();
        c.env.push(("MODE".into(), "prod".into()));
        c.stop_window = false;
        c.priority = 4;
        c.affinity_mask = 0xF;
        let json = serde_json::to_string(&c).unwrap();
        let back: HostConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(c, back);
    }
}
