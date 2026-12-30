//! Background worker: SCM polling, service details, log tails, process stats and
//! asynchronous service actions. The UI thread never blocks on the SCM.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use wsm_core::model::*;
use wsm_core::process::CpuMeter;
use wsm_core::{registry, scm};

pub const POLL_INTERVAL: Duration = Duration::from_millis(1300);

#[derive(Debug)]
pub struct DetailMsg {
    pub detail: ServiceDetail,
    pub log_out: Vec<String>,
    pub log_err: Vec<String>,
    pub log_host: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    Start,
    Stop,
    Restart,
    Pause,
    Continue,
    Install,
    Uninstall,
    ApplyEdit,
    SaveConfig,
}

#[derive(Debug)]
pub enum BackendMsg {
    Snapshot(Vec<ServiceEntry>),
    Detail(Box<DetailMsg>),
    ActionResult {
        action: ActionKind,
        target: String,
        result: Result<String, String>,
    },
    Online(bool),
}

#[derive(Clone, Debug)]
pub enum BackendAction {
    Start(String),
    Stop(String),
    Restart(String),
    Pause(String),
    Continue(String),
    Install { spec: InstallSpec, start_now: bool },
    Uninstall { name: String, purge_logs: bool },
    ApplyEdit(GenericEdit),
    SaveConfig { name: String, config: HostConfig },
}

impl BackendAction {
    fn kind(&self) -> ActionKind {
        match self {
            BackendAction::Start(_) => ActionKind::Start,
            BackendAction::Stop(_) => ActionKind::Stop,
            BackendAction::Restart(_) => ActionKind::Restart,
            BackendAction::Pause(_) => ActionKind::Pause,
            BackendAction::Continue(_) => ActionKind::Continue,
            BackendAction::Install { .. } => ActionKind::Install,
            BackendAction::Uninstall { .. } => ActionKind::Uninstall,
            BackendAction::ApplyEdit(_) => ActionKind::ApplyEdit,
            BackendAction::SaveConfig { .. } => ActionKind::SaveConfig,
        }
    }

    fn target(&self) -> String {
        match self {
            BackendAction::Start(n)
            | BackendAction::Stop(n)
            | BackendAction::Restart(n)
            | BackendAction::Pause(n)
            | BackendAction::Continue(n)
            | BackendAction::Uninstall { name: n, .. } => n.clone(),
            BackendAction::Install { spec, .. } => spec.name.clone(),
            BackendAction::ApplyEdit(e) => e.name.clone(),
            BackendAction::SaveConfig { name, .. } => name.clone(),
        }
    }
}

pub enum BackendCmd {
    Refresh,
    Select(Option<String>),
    Action(BackendAction),
}

#[derive(Clone)]
pub struct BackendHandle {
    pub tx: Sender<BackendCmd>,
}

impl BackendHandle {
    pub fn send(&self, cmd: BackendCmd) {
        let _ = self.tx.send(cmd);
    }
    pub fn refresh(&self) {
        self.send(BackendCmd::Refresh);
    }
    pub fn select(&self, name: Option<String>) {
        self.send(BackendCmd::Select(name));
    }
    pub fn action(&self, action: BackendAction) {
        self.send(BackendCmd::Action(action));
    }
}

fn log_paths(name: &str, detail: &ServiceDetail) -> (String, String, String) {
    let dir = registry::log_dir(name);
    let (out, err) = match &detail.config {
        Some(c) => (
            if c.stdout_path.trim().is_empty() {
                dir.join("stdout.log").to_string_lossy().into_owned()
            } else {
                c.stdout_path.clone()
            },
            if c.stderr_path.trim().is_empty() {
                dir.join("stderr.log").to_string_lossy().into_owned()
            } else {
                c.stderr_path.clone()
            },
        ),
        None => (
            dir.join("stdout.log").to_string_lossy().into_owned(),
            dir.join("stderr.log").to_string_lossy().into_owned(),
        ),
    };
    (out, err, dir.join("host.log").to_string_lossy().into_owned())
}

fn poll(tx: &Sender<BackendMsg>, selected: &Option<String>, meter: &mut CpuMeter) {
    match scm::list_services() {
        Ok(list) => {
            let _ = tx.send(BackendMsg::Online(true));
            let _ = tx.send(BackendMsg::Snapshot(list));
        }
        Err(e) => {
            let _ = tx.send(BackendMsg::Online(false));
            let _ = tx.send(BackendMsg::Snapshot(Vec::new()));
            let _ = e;
        }
    }
    if let Some(name) = selected {
        if let Ok(mut d) = scm::query_detail(name) {
            let pid = d
                .runtime
                .as_ref()
                .map(|r| r.app_pid)
                .filter(|p| *p != 0)
                .unwrap_or(if d.hosted { 0 } else { d.pid });
            if pid != 0 {
                d.proc_stats = meter.sample(pid);
            }
            let (out_p, err_p, host_p) = log_paths(name, &d);
            let log_out = registry::tail_lines(std::path::Path::new(&out_p), 128 * 1024, 500);
            let log_err = registry::tail_lines(std::path::Path::new(&err_p), 128 * 1024, 500);
            let log_host = registry::tail_lines(std::path::Path::new(&host_p), 64 * 1024, 200);
            let _ = tx.send(BackendMsg::Detail(Box::new(DetailMsg {
                detail: d,
                log_out,
                log_err,
                log_host,
            })));
        }
    }
}

fn run_action(action: BackendAction) -> (ActionKind, String, Result<String, String>) {
    let kind = action.kind();
    let target = action.target();
    let res: Result<String, String> = (|| match action {
        BackendAction::Start(name) => scm::start_service(&name)
            .map(|_| format!("已向 {name} 发送启动指令"))
            .map_err(|e| e.to_string()),
        BackendAction::Stop(name) => scm::stop_service(&name)
            .map(|_| format!("已向 {name} 发送停止指令"))
            .map_err(|e| e.to_string()),
        BackendAction::Continue(name) => scm::continue_service(&name)
            .map(|_| format!("已恢复 {name}"))
            .map_err(|e| e.to_string()),
        BackendAction::Pause(name) => scm::pause_service(&name)
            .map(|_| format!("已暂停 {name}"))
            .map_err(|e| e.to_string()),
        BackendAction::Restart(name) => (|| {
            let (state, _) = scm::service_state(&name).map_err(|e| e.to_string())?;
            if state != STATE_STOPPED {
                scm::stop_service(&name).map_err(|e| e.to_string())?;
                let deadline = Instant::now() + Duration::from_secs(30);
                loop {
                    std::thread::sleep(Duration::from_millis(150));
                    let (s, _) = scm::service_state(&name).map_err(|e| e.to_string())?;
                    if s == STATE_STOPPED {
                        break;
                    }
                    if Instant::now() > deadline {
                        return Err("等待服务停止超时，已取消重启".to_string());
                    }
                }
            }
            scm::start_service(&name).map_err(|e| e.to_string())?;
            Ok(format!("已重启 {name}"))
        })(),
        BackendAction::Install { spec, start_now } => (|| {
            scm::install_wrapped(&spec).map_err(|e| e.to_string())?;
            if start_now {
                std::thread::sleep(Duration::from_millis(150));
                if let Err(e) = scm::start_service(&spec.name) {
                    return Ok(format!("服务 {} 已创建，但启动失败：{}", spec.name, e));
                }
            }
            Ok(format!("服务 {} 已安装并注册为 WSM 宿主服务", spec.name))
        })(),
        BackendAction::Uninstall { name, purge_logs } => (|| {
            scm::remove_service(&name).map_err(|e| e.to_string())?;
            if purge_logs {
                let _ = std::fs::remove_dir_all(registry::log_dir(&name));
            }
            Ok(format!("服务 {name} 已停止并卸载"))
        })(),
        BackendAction::ApplyEdit(edit) => scm::apply_generic_edit(&edit)
            .map(|_| format!("服务 {} 的基础属性已更新", edit.name))
            .map_err(|e| e.to_string()),
        BackendAction::SaveConfig { name, config } => scm::save_host_config(&name, &config)
            .map(|_| format!("{name} 的运行配置已保存（重启服务后生效）"))
            .map_err(|e| e.to_string()),
    })();
    (kind, target, res)
}

/// Spawn the backend worker thread. Returns a command handle and the event receiver.
pub fn spawn() -> (BackendHandle, Receiver<BackendMsg>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<BackendCmd>();
    let (evt_tx, evt_rx) = mpsc::channel::<BackendMsg>();
    let handle = BackendHandle { tx: cmd_tx.clone() };
    std::thread::Builder::new()
        .name("wsm-backend".into())
        .spawn(move || {
            let cmd_tx_loop = cmd_tx.clone();
            let mut selected: Option<String> = None;
            let mut meter = CpuMeter::default();
            let mut last_poll: Option<Instant> = None;
            loop {
                let due = match last_poll {
                    Some(t) => t.elapsed() >= POLL_INTERVAL,
                    None => true,
                };
                if due {
                    poll(&evt_tx, &selected, &mut meter);
                    last_poll = Some(Instant::now());
                    continue;
                }
                let wait = POLL_INTERVAL.saturating_sub(last_poll.unwrap().elapsed());
                match cmd_rx.recv_timeout(wait) {
                    Ok(BackendCmd::Refresh) => {
                        last_poll = None;
                    }
                    Ok(BackendCmd::Select(name)) => {
                        selected = name;
                        last_poll = None;
                    }
                    Ok(BackendCmd::Action(action)) => {
                        let tx2 = evt_tx.clone();
                        let cmd_tx2 = cmd_tx_loop.clone();
                        std::thread::Builder::new()
                            .name("wsm-action".into())
                            .spawn(move || {
                                let (action, target, result) = run_action(action);
                                let _ = tx2.send(BackendMsg::ActionResult {
                                    action,
                                    target,
                                    result,
                                });
                                let _ = cmd_tx2.send(BackendCmd::Refresh);
                            })
                            .ok();
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .expect("spawn backend thread");
    (handle, evt_rx)
}
