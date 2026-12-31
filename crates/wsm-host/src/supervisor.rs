//! Child-process supervisor: spawn, pipes, job object, restart policy, graceful stop.

use std::ffi::c_void;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::os::windows::process::CommandExt;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, SetHandleInformation, BOOL, HANDLE, HANDLE_FLAG_INHERIT, HWND,
    LPARAM, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Console::{
    AllocConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_C_EVENT,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject, TerminateJobObject,
    JobObjectExtendedLimitInformation, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetExitCodeProcess, SetPriorityClass, SetProcessAffinityMask, TerminateProcess,
    WaitForMultipleObjects, WaitForSingleObject, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
    CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES,
    STARTUPINFOW,
};
use windows_sys::Win32::System::Services::{SERVICE_RUNNING, SERVICE_STOP_PENDING};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, PostMessageW, PostThreadMessageW, SW_HIDE, WM_CLOSE,
    WM_QUIT,
};

use wsm_core::error::wide;
use wsm_core::model::*;
use wsm_core::registry;
use wsm_core::WsmError;

use crate::logsink::LogSink;
use crate::service;

pub struct ServiceExit {
    /// true => report as failed stop with a service specific exit code.
    pub failed: bool,
    pub code: u32,
}

/// Command line: `wsm-host.exe run <ServiceName>`.
pub fn service_name_from_cmdline() -> String {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1].eq_ignore_ascii_case("run") {
        args[2].clone()
    } else {
        String::new()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn last_error() -> u32 {
    unsafe { GetLastError() }
}

unsafe extern "system" fn host_ctrl_handler(_ctrl_type: u32) -> BOOL {
    // Swallow console control events in the host process so that only the child
    // (and any helpers it spawns) reacts to Ctrl+C / Ctrl+Break.
    1
}

fn log(name: &str, msg: impl AsRef<str>) {
    registry::host_log(name, msg.as_ref());
}

// ---------------------------------------------------------------------------
// Child process
// ---------------------------------------------------------------------------

struct Child {
    process: HANDLE,
    pid: u32,
    job: HANDLE,
    started: Instant,
    started_unix_ms: u64,
    readers: Vec<JoinHandle<()>>,
    sinks: (Arc<Mutex<LogSink>>, Arc<Mutex<LogSink>>),
}

impl Drop for Child {
    fn drop(&mut self) {
        unsafe {
            if !self.job.is_null() {
                TerminateJobObject(self.job, 1);
                CloseHandle(self.job);
            }
            if !self.process.is_null() {
                CloseHandle(self.process);
            }
        }
    }
}

fn make_env_block(extra: &[(String, String)]) -> Option<Vec<u16>> {
    if extra.is_empty() {
        return None;
    }
    let mut vars: Vec<(String, String)> = std::env::vars_os()
        .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
        .collect();
    for (k, v) in extra {
        let key = k.trim();
        if key.is_empty() {
            continue;
        }
        vars.retain(|(ek, _)| !ek.eq_ignore_ascii_case(key));
        vars.push((key.to_string(), v.clone()));
    }
    let mut block: Vec<u16> = Vec::new();
    for (k, v) in vars {
        let line = format!("{k}={v}");
        block.extend(line.encode_utf16());
        block.push(0);
    }
    block.push(0);
    Some(block)
}

fn create_pipe() -> Result<(HANDLE, HANDLE), WsmError> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    let mut read: HANDLE = std::ptr::null_mut();
    let mut write: HANDLE = std::ptr::null_mut();
    let ok = unsafe { CreatePipe(&mut read, &mut write, &sa, 0) };
    if ok == 0 {
        return Err(WsmError::last());
    }
    unsafe {
        // Only the child's write end may be inherited.
        SetHandleInformation(read, HANDLE_FLAG_INHERIT, 0);
    }
    Ok((read, write))
}

fn spawn_child(name: &str, cfg: &HostConfig, use_console: bool) -> Result<Child, WsmError> {
    if cfg.app_path.trim().is_empty() {
        return Err(WsmError::other("未配置应用程序路径"));
    }
    let (out_r, out_w) = create_pipe()?;
    let (err_r, err_w) = create_pipe()?;
    let (in_file, in_handle) = if cfg.stdin_path.trim().is_empty() {
        (None, std::ptr::null_mut())
    } else {
        match File::open(cfg.stdin_path.trim()) {
            Ok(f) => {
                let h = f.as_raw_handle() as HANDLE;
                unsafe {
                    SetHandleInformation(h, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
                }
                (Some(f), h)
            }
            Err(_) => (None, std::ptr::null_mut()),
        }
    };
    let mut in_keep = in_file;

    let cmdline_str = if cfg.app_args.trim().is_empty() {
        format!("\"{}\"", cfg.app_path)
    } else {
        format!("\"{}\" {}", cfg.app_path, cfg.app_args)
    };
    let mut cmdline = wide(&cmdline_str);
    let env_block = make_env_block(&cfg.env);
    let cwd = wide(cfg.app_dir.trim());
    let cwd_ptr = if cfg.app_dir.trim().is_empty() {
        std::ptr::null()
    } else {
        cwd.as_ptr()
    };

    let mut flags: u32 = CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT;
    if !use_console {
        flags |= CREATE_NO_WINDOW;
    }

    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    si.dwFlags = STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW;
    si.wShowWindow = SW_HIDE as u16;
    si.hStdInput = in_handle;
    si.hStdOutput = out_w;
    si.hStdError = err_w;

    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let env_ptr = env_block
        .as_ref()
        .map(|b| b.as_ptr() as *const c_void)
        .unwrap_or(std::ptr::null());

    let ok = unsafe {
        CreateProcessW(
            std::ptr::null(),
            cmdline.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            flags,
            env_ptr,
            cwd_ptr,
            &si,
            &mut pi,
        )
    };
    // The parent's copies of the write ends must be closed in all cases.
    unsafe {
        CloseHandle(out_w);
        CloseHandle(err_w);
    }
    in_keep.take();
    if ok == 0 {
        let e = WsmError::last();
        unsafe {
            CloseHandle(out_r);
            CloseHandle(err_r);
        }
        return Err(WsmError {
            code: e.code,
            message: format!("启动进程失败: {}", e.message),
        });
    }
    unsafe {
        CloseHandle(pi.hThread);
    }

    // Job object so the whole process tree dies with the service.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if !job.is_null() {
        unsafe {
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            AssignProcessToJobObject(job, pi.hProcess);
        }
    }

    unsafe {
        let prio: u32 = match cfg.priority {
            1 => 0x0000_0040, // IDLE
            2 => 0x0000_4000, // BELOW_NORMAL
            3 => 0x0000_8000, // ABOVE_NORMAL
            4 => 0x0000_0080, // HIGH
            5 => 0x0000_0100, // REALTIME
            _ => 0x0000_0020, // NORMAL
        };
        SetPriorityClass(pi.hProcess, prio);
        if cfg.affinity_mask != 0 {
            SetProcessAffinityMask(pi.hProcess, cfg.affinity_mask as usize);
        }
    }

    let sink_out = Arc::new(Mutex::new(LogSink::new(
        &cfg.stdout_path,
        cfg.rotate,
        cfg.rotate_online,
        cfg.rotate_bytes,
        cfg.rotate_seconds,
        cfg.rotate_keep,
        cfg.log_timestamps,
    )));
    let sink_err = Arc::new(Mutex::new(LogSink::new(
        &cfg.stderr_path,
        cfg.rotate,
        cfg.rotate_online,
        cfg.rotate_bytes,
        cfg.rotate_seconds,
        cfg.rotate_keep,
        cfg.log_timestamps,
    )));

    let f_out = unsafe { File::from_raw_handle(out_r as _) };
    let f_err = unsafe { File::from_raw_handle(err_r as _) };
    let s_out = sink_out.clone();
    let s_err = sink_err.clone();
    let reader_out = std::thread::spawn(move || pump_lines(f_out, &s_out));
    let reader_err = std::thread::spawn(move || pump_lines(f_err, &s_err));

    let pid = pi.dwProcessId;
    log(name, format!("spawned pid={pid} cmd={cmdline_str}"));
    Ok(Child {
        process: pi.hProcess,
        pid,
        job,
        started: Instant::now(),
        started_unix_ms: now_ms(),
        readers: vec![reader_out, reader_err],
        sinks: (sink_out, sink_err),
    })
}

fn pump_lines(file: File, sink: &Arc<Mutex<LogSink>>) {
    let mut reader = BufReader::new(file);
    let mut buf: Vec<u8> = Vec::with_capacity(512);
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {
                while matches!(buf.last(), Some(b'\n') | Some(b'\r')) {
                    buf.pop();
                }
                let line = String::from_utf8_lossy(&buf);
                if let Ok(mut s) = sink.lock() {
                    s.write_line(&line);
                }
            }
            Err(_) => break,
        }
    }
}

unsafe fn exit_code_of(process: HANDLE) -> u32 {
    let mut code: u32 = 0;
    GetExitCodeProcess(process, &mut code);
    code
}

fn wait_exit(process: HANDLE, ms: u32) -> bool {
    unsafe { WaitForSingleObject(process, ms) == WAIT_OBJECT_0 }
}

// ---------------------------------------------------------------------------
// Graceful stop
// ---------------------------------------------------------------------------

struct EnumCtx {
    pid: u32,
    msg: u32,
}

unsafe extern "system" fn enum_windows_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &*(lparam as *const EnumCtx);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == ctx.pid {
        PostMessageW(hwnd, ctx.msg, 0, 0);
    }
    1
}

fn post_message_to_windows(pid: u32, msg: u32) {
    let mut ctx = EnumCtx { pid, msg };
    unsafe {
        EnumWindows(Some(enum_windows_cb), &mut ctx as *mut _ as LPARAM);
    }
}

fn post_quit_to_threads(pid: u32) {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap.is_null() {
            return;
        }
        let mut te: THREADENTRY32 = std::mem::zeroed();
        te.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        if Thread32First(snap, &mut te) != 0 {
            loop {
                if te.th32OwnerProcessID == pid {
                    PostThreadMessageW(te.th32ThreadID, WM_QUIT, 0, 0);
                }
                te.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
                if Thread32Next(snap, &mut te) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
}

fn graceful_stop(name: &str, cfg: &HostConfig, child: &Child, use_console: bool) {
    if wait_exit(child.process, 0) {
        return;
    }
    if cfg.stop_console && use_console {
        // The child runs in its own process group (CREATE_NEW_PROCESS_GROUP),
        // which disables CTRL_C delivery for that group; CTRL_BREAK is the
        // reliable console signal that reaches it. Console runtimes (Go, Rust
        // ctrlc, .NET, Node) treat it as a termination request.
        let ok = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.pid) };
        let err = if ok == 0 { last_error() } else { 0 };
        log(
            name,
            format!("stop: console signal (Ctrl+Break) ok={ok} err={err}"),
        );
        if ok != 0 && wait_exit(child.process, cfg.stop_console_ms.max(100)) {
            log(name, "stop: child exited after console signal");
            return;
        }
        // Also try a plain Ctrl+C broadcast; harmless if the child ignores it.
        unsafe {
            GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0);
        }
        if wait_exit(child.process, 100) {
            log(name, "stop: child exited after Ctrl+C");
            return;
        }
    }
    if cfg.stop_window {
        log(name, "stop: posting WM_CLOSE");
        post_message_to_windows(child.pid, WM_CLOSE);
        if wait_exit(child.process, cfg.stop_window_ms.max(100)) {
            return;
        }
    }
    if cfg.stop_thread {
        log(name, "stop: posting WM_QUIT to threads");
        post_quit_to_threads(child.pid);
        if wait_exit(child.process, cfg.stop_thread_ms.max(100)) {
            return;
        }
    }
    if cfg.stop_terminate {
        log(name, "stop: terminating job");
        unsafe {
            if !child.job.is_null() {
                TerminateJobObject(child.job, 1);
            } else {
                TerminateProcess(child.process, 1);
            }
        }
        wait_exit(child.process, 3000);
    }
}

// ---------------------------------------------------------------------------
// Hooks
// ---------------------------------------------------------------------------

fn run_hook(name: &str, tag: &str, cmd: &str) {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return;
    }
    log(name, format!("hook {tag}: {cmd}"));
    let mut child = match std::process::Command::new("cmd.exe")
        .args(["/C", cmd])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            log(name, format!("hook {tag} spawn error: {e}"));
            return;
        }
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                log(name, format!("hook {tag} exit={:?}", st.code()));
                return;
            }
            Ok(None) if Instant::now() > deadline => {
                let _ = child.kill();
                log(name, format!("hook {tag} timed out"));
                return;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return,
        }
    }
}

// ---------------------------------------------------------------------------
// Main supervisor loop
// ---------------------------------------------------------------------------

struct StateWriter<'a> {
    name: &'a str,
    state: RunState,
}

impl<'a> StateWriter<'a> {
    fn flush(&self) {
        registry::write_run_state(self.name, &self.state);
    }
}

fn check_stop() -> bool {
    service::stop_requested()
}

pub fn run(name: &str, stop_event: HANDLE) -> ServiceExit {
    let cfg = match registry::read_host_config(name) {
        Some(c) => c,
        None => {
            log(name, "config missing or invalid");
            let st = StateWriter {
                name,
                state: RunState {
                    host_pid: std::process::id(),
                    host_started_unix_ms: now_ms(),
                    action: "stopped".into(),
                    config_error: Some("缺少 WSM 宿主配置".into()),
                    ..Default::default()
                },
            };
            st.flush();
            return ServiceExit {
                failed: true,
                code: 2,
            };
        }
    };

    // A hidden console allows Ctrl+C to be delivered to console children.
    let mut use_console = false;
    if cfg.stop_console {
        unsafe {
            if AllocConsole() != 0 {
                // The host ignores console control events; the child handles them.
                SetConsoleCtrlHandler(Some(host_ctrl_handler), 1);
                use_console = true;
            }
        }
    }
    log(
        name,
        format!(
            "host starting pid={} app={} args={} console={}",
            std::process::id(),
            cfg.app_path,
            cfg.app_args,
            use_console
        ),
    );

    let mut sw = StateWriter {
        name,
        state: RunState {
            host_pid: std::process::id(),
            host_started_unix_ms: now_ms(),
            action: "starting".into(),
            ..Default::default()
        },
    };
    sw.flush();
    run_hook(name, "pre_start", &cfg.hooks.pre_start);

    let mut first_start = true;
    // Consecutive abnormal exits since the last stable run (exponential backoff).
    let mut attempt: u32 = 0;

    loop {
        if check_stop() {
            sw.state.action = "stopped".into();
            sw.state.app_pid = 0;
            sw.state.throttle_secs = None;
            sw.state.next_restart_ms = None;
            sw.flush();
            return ServiceExit {
                failed: false,
                code: 0,
            };
        }

        match spawn_child(name, &cfg, use_console) {
            Ok(mut child) => {
                sw.state.app_pid = child.pid;
                sw.state.app_started_unix_ms = child.started_unix_ms;
                sw.state.action = "running".into();
                sw.state.config_error = None;
                sw.state.throttle_secs = None;
                sw.state.next_restart_ms = None;
                sw.flush();
                if first_start {
                    service::set_status(SERVICE_RUNNING, 0, 0, 0);
                    first_start = false;
                }
                run_hook(name, "post_start", &cfg.hooks.post_start);

                // Wait for the child to exit or for a stop request.
                let objs = [child.process, stop_event];
                loop {
                    if check_stop() {
                        break;
                    }
                    let w = unsafe { WaitForMultipleObjects(2, objs.as_ptr(), 0, 500) };
                    if w == WAIT_OBJECT_0 + 1 || check_stop() {
                        break;
                    }
                    if w == WAIT_OBJECT_0 {
                        break;
                    }
                }

                if check_stop() {
                    sw.state.action = "stopping".into();
                    sw.flush();
                    service::set_status(SERVICE_STOP_PENDING, 0, 0, 40000);
                    run_hook(name, "pre_stop", &cfg.hooks.pre_stop);
                    graceful_stop(name, &cfg, &child, use_console);
                    // Closing the job kills stragglers; readers then drain the pipes.
                    let pid = child.pid;
                    let readers = std::mem::take(&mut child.readers);
                    drop(child);
                    wait_readers(&readers);
                    log(name, format!("child pid={pid} stopped"));
                    run_hook(name, "post_stop", &cfg.hooks.post_stop);
                    sw.state.action = "stopped".into();
                    sw.state.app_pid = 0;
                    sw.state.throttle_secs = None;
                    sw.state.next_restart_ms = None;
                    sw.flush();
                    return ServiceExit {
                        failed: false,
                        code: 0,
                    };
                }

                // Child exited on its own.
                let code = unsafe { exit_code_of(child.process) };
                let uptime_ms = child.started.elapsed().as_millis() as u64;
                if let Ok(mut s) = child.sinks.0.lock() {
                    s.on_child_exit();
                }
                if let Ok(mut s) = child.sinks.1.lock() {
                    s.on_child_exit();
                }
                let readers = std::mem::take(&mut child.readers);
                drop(child);
                wait_readers(&readers);
                sw.state.last_exit_code = Some(code);
                sw.state.last_exit_unix_ms = Some(now_ms());
                sw.state.app_pid = 0;
                let action = cfg.exit_action_for(code);
                log(
                    name,
                    format!("child exited code={code} uptime={uptime_ms}ms action={action:?}"),
                );
                match action {
                    ExitAction::Restart => {
                        // Exponential backoff for abnormal exits (crash or quick exit);
                        // clean exits after a stable run restart immediately.
                        let (delay, next_attempt) = cfg.next_restart_delay(code, uptime_ms, attempt);
                        attempt = next_attempt;
                        sw.state.restarts = sw.state.restarts.wrapping_add(1);
                        sw.state.action = "restarting".into();
                        sw.state.throttle_secs = if delay >= 1000 {
                            Some((delay / 1000) as u64)
                        } else {
                            None
                        };
                        sw.state.next_restart_ms = Some(delay);
                        sw.flush();
                        log(
                            name,
                            format!(
                                "restart scheduled delay={}ms next_attempt={} backoff={} factor={} max={}ms",
                                delay, attempt, cfg.backoff, cfg.backoff_factor, cfg.backoff_max_ms
                            ),
                        );
                        if delay > 0 {
                            unsafe {
                                WaitForSingleObject(stop_event, delay);
                            }
                        }
                        continue;
                    }
                    ExitAction::Ignore => {
                        sw.state.action = "stopped".into();
                        sw.state.throttle_secs = None;
                        sw.state.next_restart_ms = None;
                        sw.flush();
                        return ServiceExit {
                            failed: false,
                            code: 0,
                        };
                    }
                    ExitAction::Exit => {
                        sw.state.action = "stopped".into();
                        sw.state.throttle_secs = None;
                        sw.state.next_restart_ms = None;
                        sw.flush();
                        return ServiceExit {
                            failed: true,
                            code,
                        };
                    }
                }
            }
            Err(e) => {
                log(name, format!("spawn failed: {e}"));
                sw.state.action = "spawn_failed".into();
                sw.state.config_error = Some(e.to_string());
                sw.state.app_pid = 0;
                sw.state.last_exit_code = Some(e.code);
                sw.state.last_exit_unix_ms = Some(now_ms());
                sw.flush();
                match cfg.exit_default {
                    ExitAction::Restart => {
                        // A failed spawn counts as an abnormal exit: back off as well.
                        let (delay, next_attempt) = cfg.next_restart_delay(1, 0, attempt);
                        attempt = next_attempt;
                        sw.state.restarts = sw.state.restarts.wrapping_add(1);
                        sw.state.action = "restarting".into();
                        sw.state.throttle_secs = if delay >= 1000 {
                            Some((delay / 1000) as u64)
                        } else {
                            None
                        };
                        sw.state.next_restart_ms = Some(delay);
                        sw.flush();
                        log(
                            name,
                            format!(
                                "respawn scheduled after spawn failure delay={}ms next_attempt={}",
                                delay, attempt
                            ),
                        );
                        unsafe {
                            WaitForSingleObject(stop_event, delay);
                        }
                        continue;
                    }
                    ExitAction::Ignore => {
                        sw.state.action = "stopped".into();
                        sw.state.throttle_secs = None;
                        sw.state.next_restart_ms = None;
                        sw.flush();
                        return ServiceExit {
                            failed: false,
                            code: 0,
                        };
                    }
                    ExitAction::Exit => {
                        sw.state.action = "stopped".into();
                        sw.state.throttle_secs = None;
                        sw.state.next_restart_ms = None;
                        sw.flush();
                        return ServiceExit {
                            failed: true,
                            code: 2,
                        };
                    }
                }
            }
        }
    }
}

fn wait_readers(handles: &[JoinHandle<()>]) {
    // Give the readers a moment to drain buffered output, but never block forever
    // (a grandchild could keep the pipe open).
    let deadline = Instant::now() + Duration::from_millis(800);
    loop {
        if handles.iter().all(|h| h.is_finished()) {
            break;
        }
        if Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}


