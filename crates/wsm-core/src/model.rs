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
    /// How long the host will wait before the next restart attempt (ms), while
    /// `action == "restarting"`.
    pub next_restart_ms: Option<u32>,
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
    /// Base restart delay (also the first step of the exponential backoff).
    pub restart_delay_ms: u32,
    /// Exponential backoff after abnormal exits (crash or quick exit).
    pub backoff: bool,
    /// Multiplier per consecutive abnormal exit (2..=10).
    pub backoff_factor: u32,
    /// Upper bound for a single restart delay (ms).
    pub backoff_max_ms: u32,
    /// A run at least this long resets the backoff streak (ms).
    pub backoff_reset_ms: u32,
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
            backoff: true,
            backoff_factor: 2,
            backoff_max_ms: 60_000,
            backoff_reset_ms: 60_000,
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

    /// Decide how long to wait before the next restart attempt.
    ///
    /// Returns `(delay_ms, next_attempt)`.
    /// - With `backoff == false` the legacy behaviour is kept: quick exits
    ///   (uptime below `throttle_ms`) wait `restart_delay_ms`, stable exits
    ///   restart immediately.
    /// - With `backoff == true` an *abnormal* exit (non-zero exit code or a
    ///   quick exit) waits `restart_delay_ms * backoff_factor^attempt`, capped at
    ///   `backoff_max_ms`, and increments the attempt counter. A clean exit after
    ///   a stable run restarts immediately and resets the counter, and so does
    ///   any run lasting at least `backoff_reset_ms`.
    pub fn next_restart_delay(&self, exit_code: u32, uptime_ms: u64, attempt: u32) -> (u32, u32) {
        let quick = uptime_ms < self.throttle_ms as u64;
        if !self.backoff {
            let delay = if quick { self.restart_delay_ms.max(50) } else { 0 };
            let next = if quick { attempt.saturating_add(1).min(30) } else { 0 };
            return (delay, next);
        }
        let a = if uptime_ms >= self.backoff_reset_ms as u64 {
            0
        } else {
            attempt
        };
        let abnormal = exit_code != 0 || quick;
        if !abnormal {
            return (0, 0);
        }
        let delay = backoff_delay_ms(
            self.restart_delay_ms,
            self.backoff_factor,
            a,
            self.backoff_max_ms,
        );
        (delay, a.saturating_add(1).min(30))
    }
}

/// Exponential backoff delay: `base_ms * factor^attempt`, capped at `max_ms`.
/// `factor` is clamped to 2..=10 and the base is at least 50ms so a misconfigured
/// 0 value can never produce a busy restart loop.
pub fn backoff_delay_ms(base_ms: u32, factor: u32, attempt: u32, max_ms: u32) -> u32 {
    let base = base_ms.max(50) as u64;
    let factor = factor.clamp(2, 10) as u64;
    let cap = (max_ms as u64).max(base);
    let exp = attempt.min(24);
    let mut delay = base;
    for _ in 0..exp {
        delay = delay.saturating_mul(factor);
        if delay >= cap {
            return cap as u32;
        }
    }
    delay.min(cap) as u32
}

/// Render environment variables as multi-line text: one `KEY=VALUE` per line.
pub fn format_env_text(env: &[(String, String)]) -> String {
    env.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Parse the multi-line environment editor text: one `KEY=VALUE` per line.
/// Blank lines and lines starting with `#` are ignored; errors mention the line.
pub fn parse_env_text(text: &str) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let n = idx + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line
            .split_once('=')
            .ok_or_else(|| format!("环境变量第 {n} 行需要 KEY=VALUE 格式（当前：{line}）"))?;
        let key = k.trim();
        if key.is_empty() {
            return Err(format!("环境变量第 {n} 行缺少变量名"));
        }
        if key.chars().any(|c| c.is_control()) {
            return Err(format!("环境变量第 {n} 行的变量名含有非法控制字符"));
        }
        if v.contains('\0') {
            return Err(format!("环境变量第 {n} 行的值含有 NUL 字符"));
        }
        if out.iter().any(|(ek, _)| ek.eq_ignore_ascii_case(key)) {
            return Err(format!("环境变量 “{key}” 在第 {n} 行重复定义"));
        }
        out.push((key.to_string(), v.to_string()));
    }
    Ok(out)
}

/// Validate and normalise KEY=VALUE pairs edited in the GUI or CLI.
/// Completely empty rows are ignored; other problems are reported to the caller.
pub fn normalize_env(env: &[(String, String)]) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = Vec::with_capacity(env.len());
    for (k, v) in env {
        let key = k.trim();
        if key.is_empty() && v.trim().is_empty() {
            continue;
        }
        if key.is_empty() {
            return Err("环境变量名不能为空".into());
        }
        if key.contains('=') {
            return Err(format!("环境变量名 “{key}” 不能包含 = 号"));
        }
        if key.chars().any(|c| c.is_control()) {
            return Err(format!("环境变量名 “{key}” 含有非法控制字符"));
        }
        if v.contains('\0') {
            return Err(format!("环境变量 “{key}” 的值不能包含 NUL 字符"));
        }
        if out.iter().any(|(ek, _)| ek.eq_ignore_ascii_case(key)) {
            return Err(format!("环境变量 “{key}” 重复定义"));
        }
        out.push((key.to_string(), v.clone()));
    }
    Ok(out)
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
    fn backoff_delay_grows_and_caps() {
        assert_eq!(backoff_delay_ms(1000, 2, 0, 60_000), 1000);
        assert_eq!(backoff_delay_ms(1000, 2, 1, 60_000), 2000);
        assert_eq!(backoff_delay_ms(1000, 2, 2, 60_000), 4000);
        assert_eq!(backoff_delay_ms(1000, 2, 3, 60_000), 8000);
        assert_eq!(backoff_delay_ms(1000, 2, 6, 60_000), 60_000); // 64s capped at 60s
        assert_eq!(backoff_delay_ms(1000, 2, 60, 60_000), 60_000); // no overflow
        // Misconfigured values are clamped, never zero / never a busy loop.
        assert_eq!(backoff_delay_ms(0, 1, 3, 0), 50);
        assert_eq!(backoff_delay_ms(1000, 1, 2, 5000), 4000); // factor clamped to 2
        assert_eq!(backoff_delay_ms(1000, 99, 2, 1_000_000), 100_000); // factor clamped to 10
        assert_eq!(backoff_delay_ms(5000, 2, 1, 2000), 5000); // cap below base -> base
    }

    #[test]
    fn restart_delay_with_backoff() {
        let mut c = HostConfig::defaults_for("demo");
        assert!(c.backoff);
        assert_eq!(c.restart_delay_ms, 1500);
        assert_eq!(c.backoff_factor, 2);
        // Abnormally fast crash (non-zero code): 1.5s -> 3s -> 6s ...
        assert_eq!(c.next_restart_delay(3, 400, 0), (1500, 1));
        assert_eq!(c.next_restart_delay(3, 400, 1), (3000, 2));
        assert_eq!(c.next_restart_delay(3, 400, 2), (6000, 3));
        // Quick exit with code 0 is still abnormal.
        assert_eq!(c.next_restart_delay(0, 100, 0), (1500, 1));
        // A crash after a long stable run resets the streak before computing.
        assert_eq!(c.next_restart_delay(1, 120_000, 5), (1500, 1));
        // Clean exit after the throttle window restarts immediately, resetting.
        assert_eq!(c.next_restart_delay(0, 10_000, 4), (0, 0));
        // A run between throttle and reset keeps the attempt counter but restarts now.
        assert_eq!(c.next_restart_delay(0, 5_000, 3), (0, 0));
        // Non-zero exit after a run >= reset window: streak reset.
        assert_eq!(c.next_restart_delay(2, 61_000, 9), (1500, 1));
        // Cap applies.
        assert_eq!(c.next_restart_delay(3, 100, 20), (60_000, 21));
        // Disabled: legacy semantics (quick exit waits restart_delay_ms).
        c.backoff = false;
        assert_eq!(c.next_restart_delay(3, 400, 5), (1500, 6));
        assert_eq!(c.next_restart_delay(3, 10_000, 5), (0, 0));
        assert_eq!(c.next_restart_delay(3, 10_000, 5).1, 0);
    }

    #[test]
    fn normalize_env_rules() {
        let ok = normalize_env(&[
            ("MODE".into(), "prod".into()),
            ("  TOKEN ".into(), "a=b c".into()),
            ("".into(), "  ".into()),
        ])
        .unwrap();
        assert_eq!(ok, vec![("MODE".to_string(), "prod".to_string()), ("TOKEN".to_string(), "a=b c".to_string())]);
        assert!(normalize_env(&[("".into(), "x".into())]).is_err());
        assert!(normalize_env(&[("A=B".into(), "x".into())]).is_err());
        assert!(normalize_env(&[("A".into(), "1".into()), ("a".into(), "2".into())]).is_err());
        assert!(normalize_env(&[("A\u{0007}B".into(), "1".into())]).is_err());
        assert!(normalize_env(&[]).unwrap().is_empty());
    }

    #[test]
    fn env_text_lines_roundtrip() {
        let text = "  MODE=prod  \n\n# comment line\nURL=http://a?x=1&y=2\nEMPTY=\n";
        let env = parse_env_text(text).unwrap();
        assert_eq!(
            env,
            vec![
                ("MODE".to_string(), "prod".to_string()),
                ("URL".to_string(), "http://a?x=1&y=2".to_string()),
                ("EMPTY".to_string(), String::new()),
            ]
        );
        assert_eq!(format_env_text(&env), "MODE=prod\nURL=http://a?x=1&y=2\nEMPTY=");
        assert!(format_env_text(&[]).is_empty());
        assert!(parse_env_text("").unwrap().is_empty());
        assert!(parse_env_text("NO_EQUALS").unwrap_err().contains("第 1 行"));
        assert!(parse_env_text("A=1\n\nbad line").unwrap_err().contains("第 3 行"));
        assert!(parse_env_text("=value").unwrap_err().contains("缺少变量名"));
        assert!(parse_env_text("A=1\na=2").unwrap_err().contains("重复"));
        assert!(parse_env_text("A=1\nB=2\nC=3").unwrap().len() == 3);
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
