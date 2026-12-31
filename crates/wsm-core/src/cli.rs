use crate::model::*;
use crate::registry;
use crate::scm;
use crate::{Result, WsmError};

fn err_exit(e: WsmError) -> i32 {
    eprintln!("[WSM] 错误: {e}");
    1
}

fn usage() {
    println!(
        r#"WSM // NEON SERVICE GRID  —  NSSM 风格命令行

用法:
  wsm list                               列出所有服务
  wsm status <服务名>                    查看服务详情
  wsm install <服务名> <程序路径> [参数...]
          [--display <显示名>] [--desc <描述>] [--dir <工作目录>]
          [--start auto|delayed|manual|disabled|system|boot]
          [--stdout <路径>] [--stderr <路径>]
          [--exit restart|ignore|exit] [--account <账户> --password <密码>]
  wsm edit <服务名> [--display <名>] [--desc <描述>]
          [--start auto|manual|disabled|system|boot] [--delayed on|off]
          [--deps <a,b>] [--account <账户> [--password <密码>]]
                                         修改服务的基础属性（SCM 配置）
  wsm remove <服务名>                    停止并删除服务
  wsm start|stop|restart|pause|continue <服务名>
  wsm config <服务名>                    打印宿主配置 JSON
  wsm set <服务名> <键> <值>             修改宿主配置
       键: args, dir, exe, exit-default, throttle-ms, restart-delay-ms,
           backoff (on/off), backoff-factor (2-10), backoff-max-ms, backoff-reset-ms,
           env KEY=VALUE, stdout, stderr, stdin, priority, affinity, rotate (on/off),
           rotate-online, rotate-bytes, rotate-seconds, rotate-keep, timestamps (on/off),
           stop-console, stop-window, stop-thread, stop-terminate (on/off)
  wsm tail <服务名> [stdout|stderr|host] [行数]
  wsm version
  wsm gui                                打开图形界面主窗口

图形界面快捷入口（以下命令不带参数时不会报错，而是直接打开对应界面）:
  wsm install                            打开「部署宿主服务」向导
  wsm edit [服务名]                      打开「编辑基础属性」弹窗（不指定服务名则编辑列表首个服务）
  wsm status|config|start|stop|restart|remove|tail|set
                                         打开图形界面主窗口
"#
    );
}

fn on_off(s: &str) -> Option<bool> {
    match s.to_ascii_lowercase().as_str() {
        "on" | "1" | "true" | "yes" => Some(true),
        "off" | "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

fn state_label(state: u32) -> &'static str {
    match state {
        STATE_STOPPED => "STOPPED",
        STATE_START_PENDING => "START_PENDING",
        STATE_STOP_PENDING => "STOP_PENDING",
        STATE_RUNNING => "RUNNING",
        STATE_CONTINUE_PENDING => "CONTINUE_PENDING",
        STATE_PAUSE_PENDING => "PAUSE_PENDING",
        STATE_PAUSED => "PAUSED",
        _ => "UNKNOWN",
    }
}

/// Entry point shared by `wsm.exe <args>` and `wsm-host.exe cli <args>`.
pub fn run_cli(args: &[String]) -> i32 {
    if args.is_empty() {
        usage();
        return 2;
    }
    let cmd = args[0].to_ascii_lowercase();
    let rest = &args[1..];
    let r: Result<i32> = match cmd.as_str() {
        "help" | "-h" | "--help" => {
            usage();
            Ok(0)
        }
        "version" => {
            println!("WSM {} // cyberpunk service manager", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        "list" => cmd_list(),
        "status" => cmd_status(rest),
        "install" => cmd_install(rest),
        "edit" => cmd_edit(rest),
        "remove" | "uninstall" | "delete" => cmd_remove(rest),
        "start" => cmd_simple(rest, "start"),
        "stop" => cmd_simple(rest, "stop"),
        "restart" => cmd_restart(rest),
        "pause" => cmd_simple(rest, "pause"),
        "continue" | "resume" => cmd_simple(rest, "continue"),
        "config" => cmd_config(rest),
        "set" => cmd_set(rest),
        "tail" => cmd_tail(rest),
        other => Err(WsmError::other(format!("未知命令: {other}（使用 wsm help 查看帮助）"))),
    };
    match r {
        Ok(code) => code,
        Err(e) => err_exit(e),
    }
}

fn cmd_list() -> Result<i32> {
    let list = scm::list_services()?;
    println!(
        "{:<32} {:<18} {:<7} {:<8} {}",
        "NAME", "STATE", "PID", "TYPE", "DISPLAY"
    );
    for s in list {
        println!(
            "{:<32} {:<18} {:<7} {:<8} {}",
            s.name,
            state_label(s.state),
            if s.pid == 0 { "-".into() } else { s.pid.to_string() },
            if s.hosted_hint { "WSM" } else { "NATIVE" },
            s.display_name
        );
    }
    Ok(0)
}

fn cmd_status(rest: &[String]) -> Result<i32> {
    let name = rest.first().ok_or_else(|| WsmError::other("缺少服务名"))?;
    let d = scm::query_detail(name)?;
    println!("服务名      : {}", d.name);
    println!("显示名      : {}", d.display_name);
    println!("状态        : {}  PID={}", state_label(d.state), d.pid);
    println!("启动类型    : {}{}", d.start_kind.label(), if d.delayed_auto { "（延迟）" } else { "" });
    println!("运行账户    : {}", d.account);
    println!("二进制路径  : {}", d.binary_path);
    println!("描述        : {}", d.description);
    if !d.dependencies.is_empty() {
        println!("依赖        : {}", d.dependencies.join(", "));
    }
    println!("WSM 宿主    : {}", if d.hosted { "是" } else { "否" });
    if let Some(c) = &d.config {
        println!("程序路径    : {}", c.app_path);
        println!("程序参数    : {}", c.app_args);
        println!("工作目录    : {}", c.app_dir);
        println!("退出动作    : {}  节流={}ms  重启延迟={}ms", c.exit_default.tag(), c.throttle_ms, c.restart_delay_ms);
        println!("日志 stdout : {}", c.stdout_path);
        println!("日志 stderr : {}", c.stderr_path);
    }
    if let Some(rt) = &d.runtime {
        println!(
            "运行时      : action={} host_pid={} app_pid={} restarts={} last_exit={:?}",
            rt.action, rt.host_pid, rt.app_pid, rt.restarts, rt.last_exit_code
        );
    }
    Ok(0)
}

fn cmd_install(rest: &[String]) -> Result<i32> {
    if rest.len() < 2 {
        return Err(WsmError::other("用法: wsm install <服务名> <程序路径> [参数...]"));
    }
    let name = rest[0].clone();
    let mut exe = String::new();
    let mut app_args: Vec<String> = Vec::new();
    let mut display = String::new();
    let mut desc = String::new();
    let mut dir = String::new();
    let mut stdout = String::new();
    let mut stderr = String::new();
    let mut start = StartKind::Auto;
    let mut delayed = false;
    let mut exit_default = ExitAction::Restart;
    let mut account = String::new();
    let mut password = String::new();
    let mut i = 1;
    let mut positional_started = false;
    while i < rest.len() {
        let a = &rest[i];
        let need = |name: &str| -> Result<String> {
            rest.get(i + 1)
                .cloned()
                .ok_or_else(|| WsmError::other(format!("选项 {name} 缺少值")))
        };
        if !positional_started && exe.is_empty() && !a.starts_with("--") {
            exe = a.clone();
            i += 1;
            continue;
        }
        match a.as_str() {
            "--display" => {
                display = need("--display")?;
                i += 2;
            }
            "--desc" => {
                desc = need("--desc")?;
                i += 2;
            }
            "--dir" => {
                dir = need("--dir")?;
                i += 2;
            }
            "--start" => {
                let v = need("--start")?;
                match v.as_str() {
                    "auto" => start = StartKind::Auto,
                    "delayed" => {
                        start = StartKind::Auto;
                        delayed = true;
                    }
                    "manual" | "demand" => start = StartKind::Manual,
                    "disabled" => start = StartKind::Disabled,
                    "system" => start = StartKind::System,
                    "boot" => start = StartKind::Boot,
                    _ => return Err(WsmError::other(format!("未知启动类型: {v}"))),
                }
                i += 2;
            }
            "--stdout" => {
                stdout = need("--stdout")?;
                i += 2;
            }
            "--stderr" => {
                stderr = need("--stderr")?;
                i += 2;
            }
            "--exit" => {
                let v = need("--exit")?;
                exit_default = ExitAction::from_tag(&v)
                    .ok_or_else(|| WsmError::other(format!("未知退出动作: {v}")))?;
                i += 2;
            }
            "--account" => {
                account = need("--account")?;
                i += 2;
            }
            "--password" => {
                password = need("--password")?;
                i += 2;
            }
            "--" => {
                app_args.extend(rest[i + 1..].iter().cloned());
                break;
            }
            _ => {
                // Remaining tokens are application arguments.
                positional_started = true;
                app_args.push(a.clone());
                i += 1;
            }
        }
    }
    if exe.is_empty() {
        return Err(WsmError::other("缺少程序路径"));
    }
    let app_path = if std::path::Path::new(&exe).is_absolute() {
        exe.clone()
    } else {
        std::fs::canonicalize(&exe)
            .map(|p| p.to_string_lossy().trim_start_matches("\\\\?\\").to_string())
            .unwrap_or(exe.clone())
    };
    let mut cfg = HostConfig::defaults_for(&name);
    cfg.app_path = app_path;
    cfg.app_args = join_args(&app_args);
    cfg.app_dir = dir;
    cfg.exit_default = exit_default;
    if !stdout.is_empty() {
        cfg.stdout_path = stdout;
    }
    if !stderr.is_empty() {
        cfg.stderr_path = stderr;
    }
    let display_name = if display.is_empty() { name.clone() } else { display };
    if desc.is_empty() {
        desc = format!("Managed by WSM ({} 托管)", name);
    }
    let spec = InstallSpec {
        name: name.clone(),
        display_name,
        description: desc,
        start_kind: start,
        delayed_auto: delayed,
        account,
        password,
        config: cfg,
    };
    scm::install_wrapped(&spec)?;
    println!("服务 {name} 已安装（宿主: {}）", scm::host_exe_path()?);
    Ok(0)
}

fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if a.contains(' ') && !a.starts_with('"') {
                format!("\"{}\"", a)
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn cmd_edit(rest: &[String]) -> Result<i32> {
    let name = rest.first().ok_or_else(|| WsmError::other("缺少服务名"))?;
    let d = scm::query_detail(name)?;
    let mut edit = GenericEdit {
        name: d.name.clone(),
        display_name: d.display_name.clone(),
        description: d.description.clone(),
        start_kind: d.start_kind,
        delayed_auto: d.delayed_auto,
        account: String::new(),
        password: String::new(),
        dependencies: d.dependencies.clone(),
        keep_account: true,
    };
    let mut i = 1;
    while i < rest.len() {
        let val = |i: usize| -> Result<String> {
            rest.get(i + 1)
                .cloned()
                .ok_or_else(|| WsmError::other(format!("选项 {} 缺少值", rest[i])))
        };
        match rest[i].as_str() {
            "--display" => {
                edit.display_name = val(i)?;
                i += 2;
            }
            "--desc" => {
                edit.description = val(i)?;
                i += 2;
            }
            "--start" => {
                let v = val(i)?;
                edit.start_kind = match v.as_str() {
                    "auto" => StartKind::Auto,
                    "manual" | "demand" => StartKind::Manual,
                    "disabled" => StartKind::Disabled,
                    "system" => StartKind::System,
                    "boot" => StartKind::Boot,
                    _ => return Err(WsmError::other(format!("未知启动类型: {v}"))),
                };
                i += 2;
            }
            "--delayed" => {
                let v = val(i)?;
                edit.delayed_auto = on_off(&v).ok_or_else(|| WsmError::other("--delayed 需要 on/off"))?;
                i += 2;
            }
            "--deps" => {
                let v = val(i)?;
                edit.dependencies = v
                    .split(|c| c == ',' || c == ';' || c == ' ')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                i += 2;
            }
            "--account" => {
                edit.account = val(i)?;
                edit.keep_account = false;
                i += 2;
            }
            "--password" => {
                edit.password = val(i)?;
                i += 2;
            }
            other => return Err(WsmError::other(format!("未知选项: {other}"))),
        }
    }
    scm::apply_generic_edit(&edit)?;
    println!("服务 {name} 的基础属性已更新");
    Ok(0)
}

fn cmd_remove(rest: &[String]) -> Result<i32> {
    let name = rest.first().ok_or_else(|| WsmError::other("缺少服务名"))?;
    scm::remove_service(name)?;
    println!("服务 {name} 已删除");
    Ok(0)
}

fn cmd_simple(rest: &[String], action: &str) -> Result<i32> {
    let name = rest.first().ok_or_else(|| WsmError::other("缺少服务名"))?;
    match action {
        "start" => scm::start_service(name)?,
        "stop" => scm::stop_service(name)?,
        "pause" => scm::pause_service(name)?,
        "continue" => scm::continue_service(name)?,
        _ => return Err(WsmError::other("未知动作")),
    }
    println!("{action} {name} -> 已发送请求");
    Ok(0)
}

fn cmd_restart(rest: &[String]) -> Result<i32> {
    let name = rest.first().ok_or_else(|| WsmError::other("缺少服务名"))?;
    let (state, _) = scm::service_state(name)?;
    if state != STATE_STOPPED {
        scm::stop_service(name)?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            std::thread::sleep(std::time::Duration::from_millis(150));
            let (s, _) = scm::service_state(name)?;
            if s == STATE_STOPPED {
                break;
            }
            if std::time::Instant::now() > deadline {
                return Err(WsmError::other("等待服务停止超时"));
            }
        }
    }
    scm::start_service(name)?;
    println!("restart {name} -> 已发送请求");
    Ok(0)
}

fn cmd_config(rest: &[String]) -> Result<i32> {
    let name = rest.first().ok_or_else(|| WsmError::other("缺少服务名"))?;
    match registry::read_host_config(name) {
        Some(cfg) => {
            println!("{}", serde_json::to_string_pretty(&cfg).unwrap_or_default());
            Ok(0)
        }
        None => Err(WsmError::other(format!("服务 {name} 没有 WSM 宿主配置"))),
    }
}

fn cmd_set(rest: &[String]) -> Result<i32> {
    if rest.len() < 3 {
        return Err(WsmError::other("用法: wsm set <服务名> <键> <值>"));
    }
    let name = &rest[0];
    let key = rest[1].to_ascii_lowercase();
    let value = rest[2..].join(" ");
    let mut cfg = registry::read_host_config(name)
        .ok_or_else(|| WsmError::other(format!("服务 {name} 没有 WSM 宿主配置")))?;
    let num = |v: &str| -> Result<u32> {
        v.trim()
            .parse::<u32>()
            .map_err(|_| WsmError::other(format!("无效数字: {v}")))
    };
    let flag = |v: &str| -> Result<bool> {
        on_off(&v).ok_or_else(|| WsmError::other(format!("需要 on/off: {v}")))
    };
    match key.as_str() {
        "args" => cfg.app_args = value,
        "dir" => cfg.app_dir = value,
        "exe" => cfg.app_path = value,
        "stdout" => cfg.stdout_path = value,
        "stderr" => cfg.stderr_path = value,
        "stdin" => cfg.stdin_path = value,
        "exit-default" => {
            cfg.exit_default = ExitAction::from_tag(&value)
                .ok_or_else(|| WsmError::other("需要 restart|ignore|exit"))?
        }
        "throttle-ms" => cfg.throttle_ms = num(&value)?,
        "restart-delay-ms" => cfg.restart_delay_ms = num(&value)?,
        "backoff" => cfg.backoff = flag(&value)?,
        "backoff-factor" => {
            let f = num(&value)?;
            if !(2..=10).contains(&f) {
                return Err(WsmError::other("backoff-factor 需在 2 到 10 之间"));
            }
            cfg.backoff_factor = f;
        }
        "backoff-max-ms" => cfg.backoff_max_ms = num(&value)?,
        "backoff-reset-ms" => cfg.backoff_reset_ms = num(&value)?,
        "priority" => cfg.priority = num(&value)?,
        "affinity" => {
            cfg.affinity_mask = u64::from_str_radix(value.trim_start_matches("0x"), 16)
                .map_err(|_| WsmError::other("亲和性需为十六进制掩码，如 0xF"))?
        }
        "rotate" => cfg.rotate = flag(&value)?,
        "rotate-online" => cfg.rotate_online = flag(&value)?,
        "rotate-bytes" => cfg.rotate_bytes = num(&value)? as u64,
        "rotate-seconds" => cfg.rotate_seconds = num(&value)? as u64,
        "rotate-keep" => cfg.rotate_keep = num(&value)?,
        "timestamps" => cfg.log_timestamps = flag(&value)?,
        "stop-console" => cfg.stop_console = flag(&value)?,
        "stop-window" => cfg.stop_window = flag(&value)?,
        "stop-thread" => cfg.stop_thread = flag(&value)?,
        "stop-terminate" => cfg.stop_terminate = flag(&value)?,
        "stop-console-ms" => cfg.stop_console_ms = num(&value)?,
        "stop-window-ms" => cfg.stop_window_ms = num(&value)?,
        "stop-thread-ms" => cfg.stop_thread_ms = num(&value)?,
        "env" => {
            // env KEY=VALUE  (replaces existing KEY)
            if let Some((k, v)) = value.split_once('=') {
                cfg.env.retain(|(ek, _)| ek != k);
                cfg.env.push((k.to_string(), v.to_string()));
            } else {
                return Err(WsmError::other("env 需要 KEY=VALUE 格式"));
            }
        }
        other => return Err(WsmError::other(format!("未知配置键: {other}"))),
    }
    // Reject malformed environments early (empty names, duplicates, '=' in key).
    cfg.env = normalize_env(&cfg.env).map_err(WsmError::other)?;
    scm::save_host_config(name, &cfg)?;
    println!("服务 {name} 配置已更新（重启服务后生效）");
    Ok(0)
}

fn cmd_tail(rest: &[String]) -> Result<i32> {
    let name = rest.first().ok_or_else(|| WsmError::other("缺少服务名"))?;
    let which = rest.get(1).map(|s| s.as_str()).unwrap_or("stdout");
    let lines: usize = rest
        .get(2)
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(40);
    let dir = registry::log_dir(name);
    let file = match which {
        "stderr" => dir.join("stderr.log"),
        "host" => dir.join("host.log"),
        _ => dir.join("stdout.log"),
    };
    for l in registry::tail_lines(&file, 256 * 1024, lines) {
        println!("{l}");
    }
    Ok(0)
}
