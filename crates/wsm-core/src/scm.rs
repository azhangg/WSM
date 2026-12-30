use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA,
    ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_CANNOT_ACCEPT_CTRL, ERROR_SERVICE_DISABLED,
    ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService, CreateServiceW,
    DeleteService, EnumServicesStatusExW, OpenSCManagerW, OpenServiceW, QueryServiceConfig2W,
    QueryServiceConfigW, QueryServiceStatusEx, StartServiceW, ENUM_SERVICE_STATUS_PROCESSW,
    QUERY_SERVICE_CONFIGW, SC_ENUM_PROCESS_INFO, SC_HANDLE, SC_MANAGER_ALL_ACCESS, SC_MANAGER_CONNECT,
    SC_MANAGER_ENUMERATE_SERVICE, SC_STATUS_PROCESS_INFO, SERVICE_ALL_ACCESS, SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
    SERVICE_CONFIG_DESCRIPTION, SERVICE_CONTROL_CONTINUE, SERVICE_CONTROL_PAUSE,
    SERVICE_CONTROL_STOP, SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DESCRIPTIONW, SERVICE_ERROR_NORMAL,
    SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_STATE_ALL,
    SERVICE_STATUS, SERVICE_STATUS_PROCESS, SERVICE_WIN32, SERVICE_WIN32_OWN_PROCESS,
};
use windows_sys::Win32::UI::Shell::IsUserAnAdmin;

use crate::error::{pwstr_to_string, wide, Result, WsmError};
use crate::model::*;
use crate::registry;

pub const HOST_EXE_NAME: &str = "wsm-host.exe";
const SERVICE_DELETE: u32 = 0x0001_0000;
const SERVICE_START_ACCESS: u32 = 0x0010;
const SERVICE_CHANGE_CONFIG_ACCESS: u32 = 0x0002;

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

fn last_err() -> WsmError {
    WsmError::last()
}

// ---------------------------------------------------------------------------
// RAII wrappers
// ---------------------------------------------------------------------------

pub struct ScManager(SC_HANDLE);

impl ScManager {
    pub fn connect(access: u32) -> Result<Self> {
        let h = unsafe { OpenSCManagerW(std::ptr::null(), std::ptr::null(), access) };
        if h.is_null() {
            Err(last_err())
        } else {
            Ok(Self(h))
        }
    }

    pub fn open(&self, name: &str, access: u32) -> Result<ScService> {
        let wname = wide(name);
        let h = unsafe { OpenServiceW(self.0, wname.as_ptr(), access) };
        if h.is_null() {
            Err(map_service_err(unsafe { GetLastError() }, name))
        } else {
            Ok(ScService(h))
        }
    }
}

impl Drop for ScManager {
    fn drop(&mut self) {
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

pub struct ScService(pub SC_HANDLE);

impl Drop for ScService {
    fn drop(&mut self) {
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

fn map_service_err(code: u32, name: &str) -> WsmError {
    match code {
        ERROR_SERVICE_DOES_NOT_EXIST => WsmError::win32(code),
        ERROR_ACCESS_DENIED => WsmError {
            code,
            message: format!("拒绝访问：需要管理员权限（{}）", crate::error::format_win32(code)),
        },
        ERROR_SERVICE_ALREADY_RUNNING => WsmError {
            code,
            message: "服务已经在运行".into(),
        },
        ERROR_SERVICE_NOT_ACTIVE => WsmError {
            code,
            message: "服务当前未运行".into(),
        },
        ERROR_SERVICE_DISABLED => WsmError {
            code,
            message: "服务已被禁用，无法启动".into(),
        },
        ERROR_SERVICE_CANNOT_ACCEPT_CTRL => WsmError {
            code,
            message: "服务当前状态不接受该控制命令".into(),
        },
        _ => {
            let mut e = WsmError::win32(code);
            if e.message.is_empty() {
                e.message = format!("操作服务 {name} 失败");
            }
            e
        }
    }
}

// ---------------------------------------------------------------------------
// Enumeration
// ---------------------------------------------------------------------------

pub fn list_services() -> Result<Vec<ServiceEntry>> {
    let sc = ScManager::connect(SC_MANAGER_ENUMERATE_SERVICE | SC_MANAGER_CONNECT)?;
    let mut out = Vec::new();
    let mut buf: Vec<u64> = vec![0; 32 * 1024]; // 256 KiB
    let mut resume: u32 = 0;
    loop {
        let mut needed: u32 = 0;
        let mut returned: u32 = 0;
        let ok = unsafe {
            EnumServicesStatusExW(
                sc.0,
                SC_ENUM_PROCESS_INFO as _,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr() as *mut u8,
                (buf.len() * 8) as u32,
                &mut needed,
                &mut returned,
                &mut resume,
                std::ptr::null(),
            )
        };
        let err = if ok == 0 { unsafe { GetLastError() } } else { 0 };
        if ok == 0 && err != ERROR_MORE_DATA {
            if err == ERROR_INSUFFICIENT_BUFFER && needed > 0 {
                buf.resize((needed as usize / 8) + 8192, 0);
                continue;
            }
            return Err(WsmError::win32(err));
        }
        unsafe {
            let items = std::slice::from_raw_parts(
                buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW,
                returned as usize,
            );
            for it in items {
                let st: &SERVICE_STATUS_PROCESS = &it.ServiceStatusProcess;
                let name = pwstr_to_string(it.lpServiceName);
                let display = pwstr_to_string(it.lpDisplayName);
                let hosted_hint = registry::read_config_json(&name).is_some();
                out.push(ServiceEntry {
                    name,
                    display_name: if display.is_empty() { String::new() } else { display },
                    state: st.dwCurrentState,
                    pid: st.dwProcessId,
                    controls_accepted: st.dwControlsAccepted,
                    hosted_hint,
                });
            }
        }
        if ok != 0 {
            break;
        }
        // More data: grow the buffer for the next round.
        let want = (needed as usize / 8).max(buf.len() + 8192) + 4096;
        buf.resize(want, 0);
    }
    out.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
    });
    Ok(out)
}

// ---------------------------------------------------------------------------
// Detail
// ---------------------------------------------------------------------------

struct RawConfig {
    display_name: String,
    binary_path: String,
    start_kind: StartKind,
    account: String,
    dependencies: Vec<String>,
}

fn query_raw_config(h: SC_HANDLE) -> Result<RawConfig> {
    unsafe {
        // First call to learn the size.
        let mut sz = 0u32;
        let r = QueryServiceConfigW(h, std::ptr::null_mut(), 0, &mut sz);
        if r == 0 {
            let e = GetLastError();
            if e != ERROR_INSUFFICIENT_BUFFER {
                return Err(WsmError::win32(e));
            }
        }
        let mut bytes = sz as usize;
        let min_bytes = std::mem::size_of::<QUERY_SERVICE_CONFIGW>() + 512;
        if bytes < min_bytes {
            bytes = min_bytes;
        }
        for _ in 0..4 {
            let mut buf = vec![0u64; (bytes + 7) / 8 + 8];
            let mut needed2: u32 = 0;
            let r = QueryServiceConfigW(
                h,
                buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW,
                (buf.len() * 8) as u32,
                &mut needed2,
            );
            if r != 0 {
                let cfg = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                let deps_raw = cfg.lpDependencies;
                let mut deps = Vec::new();
                if !deps_raw.is_null() {
                    let mut p = deps_raw as *const u16;
                    loop {
                        let s = pwstr_to_string(p);
                        if s.is_empty() {
                            break;
                        }
                        p = p.add(s.encode_utf16().count() + 1);
                        deps.push(s);
                    }
                }
                let account = pwstr_to_string(cfg.lpServiceStartName);
                return Ok(RawConfig {
                    display_name: pwstr_to_string(cfg.lpDisplayName),
                    binary_path: pwstr_to_string(cfg.lpBinaryPathName),
                    start_kind: StartKind::from_code(cfg.dwStartType),
                    account,
                    dependencies: deps,
                });
            }
            let e = GetLastError();
            if e == ERROR_INSUFFICIENT_BUFFER {
                bytes = (needed2 as usize).max(bytes * 2);
                if bytes > 4 * 1024 * 1024 {
                    return Err(WsmError::win32(e));
                }
                continue;
            }
            return Err(WsmError::win32(e));
        }
        Err(WsmError::other("QueryServiceConfigW: 缓冲区不足"))
    }
}

fn query_description(h: SC_HANDLE) -> String {
    unsafe {
        let mut needed: u32 = 0;
        QueryServiceConfig2W(
            h,
            SERVICE_CONFIG_DESCRIPTION,
            std::ptr::null_mut(),
            0,
            &mut needed,
        );
        if needed == 0 {
            return String::new();
        }
        let mut buf = vec![0u64; (needed as usize + 7) / 8 + 4];
        let mut needed2 = 0u32;
        let ok = QueryServiceConfig2W(
            h,
            SERVICE_CONFIG_DESCRIPTION,
            buf.as_mut_ptr() as *mut u8,
            (buf.len() * 8) as u32,
            &mut needed2,
        );
        if ok == 0 {
            return String::new();
        }
        let d = &*(buf.as_ptr() as *const SERVICE_DESCRIPTIONW);
        pwstr_to_string(d.lpDescription)
    }
}

fn query_delayed(h: SC_HANDLE) -> bool {
    unsafe {
        let mut info = SERVICE_DELAYED_AUTO_START_INFO {
            fDelayedAutostart: 0,
        };
        let mut needed = 0u32;
        let ok = QueryServiceConfig2W(
            h,
            SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
            &mut info as *mut _ as *mut u8,
            std::mem::size_of::<SERVICE_DELAYED_AUTO_START_INFO>() as u32,
            &mut needed,
        );
        ok != 0 && info.fDelayedAutostart != 0
    }
}

fn query_status(h: SC_HANDLE) -> Result<SERVICE_STATUS_PROCESS> {
    unsafe {
        let mut sp: SERVICE_STATUS_PROCESS = std::mem::zeroed();
        let mut needed = 0u32;
        let ok = QueryServiceStatusEx(
            h,
            SC_STATUS_PROCESS_INFO as _,
            &mut sp as *mut _ as *mut u8,
            std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut needed,
        );
        if ok == 0 {
            Err(last_err())
        } else {
            Ok(sp)
        }
    }
}

pub fn hosted_bin_path(bin: &str) -> bool {
    bin.to_ascii_lowercase().contains(HOST_EXE_NAME)
}

/// Full detail for one service (config + SCM status + WSM config + runtime state).
pub fn query_detail(name: &str) -> Result<ServiceDetail> {
    let sc = ScManager::connect(SC_MANAGER_CONNECT)?;
    let svc = sc.open(name, SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS)?;
    let raw = query_raw_config(svc.0)?;
    let description = query_description(svc.0);
    let delayed = query_delayed(svc.0);
    let st = query_status(svc.0)?;
    let config = registry::read_host_config(name);
    let runtime = registry::read_run_state(name);
    let hosted = hosted_bin_path(&raw.binary_path) || config.is_some();
    Ok(ServiceDetail {
        name: name.to_string(),
        display_name: raw.display_name,
        description,
        binary_path: raw.binary_path,
        start_kind: raw.start_kind,
        delayed_auto: delayed,
        account: raw.account,
        dependencies: raw.dependencies,
        state: st.dwCurrentState,
        pid: st.dwProcessId,
        exit_code: st.dwWin32ExitCode,
        controls_accepted: st.dwControlsAccepted,
        hosted,
        config,
        runtime,
        proc_stats: None,
    })
}

// ---------------------------------------------------------------------------
// Control actions
// ---------------------------------------------------------------------------

fn with_service<T>(name: &str, access: u32, f: impl FnOnce(SC_HANDLE) -> Result<T>) -> Result<T> {
    let sc = ScManager::connect(SC_MANAGER_CONNECT)?;
    let svc = sc.open(name, access)?;
    f(svc.0)
}

pub fn start_service(name: &str) -> Result<()> {
    with_service(name, SERVICE_START_ACCESS | SERVICE_QUERY_STATUS, |h| {
        let r = unsafe { StartServiceW(h, 0, std::ptr::null()) };
        if r == 0 {
            Err(map_service_err(unsafe { GetLastError() }, name))
        } else {
            Ok(())
        }
    })
}

pub fn control_service(name: &str, control: u32) -> Result<()> {
    with_service(name, 0x0020 | 0x0040 | SERVICE_QUERY_STATUS, |h| {
        let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        let r = unsafe { ControlService(h, control, &mut st) };
        if r == 0 {
            Err(map_service_err(unsafe { GetLastError() }, name))
        } else {
            Ok(())
        }
    })
}

pub fn stop_service(name: &str) -> Result<()> {
    control_service(name, SERVICE_CONTROL_STOP)
}

pub fn pause_service(name: &str) -> Result<()> {
    control_service(name, SERVICE_CONTROL_PAUSE)
}

pub fn continue_service(name: &str) -> Result<()> {
    control_service(name, SERVICE_CONTROL_CONTINUE)
}

pub fn service_state(name: &str) -> Result<(u32, u32)> {
    with_service(name, SERVICE_QUERY_STATUS, |h| {
        let sp = query_status(h)?;
        Ok((sp.dwCurrentState, sp.dwProcessId))
    })
}

// ---------------------------------------------------------------------------
// Install / remove / edit
// ---------------------------------------------------------------------------

pub fn host_exe_path() -> Result<String> {
    if let Ok(p) = std::env::var("WSM_HOST_EXE") {
        if !p.is_empty() {
            return Ok(p);
        }
    }
    let me = std::env::current_exe().map_err(|e| WsmError::other(e.to_string()))?;
    let dir = me.parent().unwrap_or(std::path::Path::new("."));
    for cand in [dir.join(HOST_EXE_NAME), dir.join("wsm-host.exe")] {
        if cand.exists() {
            return Ok(cand.to_string_lossy().into_owned());
        }
    }
    // Development fallback: target\<profile>\wsm-host.exe next to this binary.
    Err(WsmError::other(format!(
        "找不到服务宿主程序 {}（应与本程序位于同一目录）",
        HOST_EXE_NAME
    )))
}

pub fn service_bin_path(host_exe: &str, name: &str) -> String {
    format!("\"{host_exe}\" run \"{name}\"")
}

/// Create the Windows service, then persist the host config.
pub fn install_wrapped(spec: &InstallSpec) -> Result<()> {
    validate_service_name(&spec.name)?;
    let cfg = &spec.config;
    if cfg.app_path.trim().is_empty() {
        return Err(WsmError::other("应用程序路径不能为空"));
    }
    if !std::path::Path::new(&cfg.app_path).exists() {
        return Err(WsmError::other(format!(
            "应用程序不存在：{}",
            cfg.app_path
        )));
    }
    let host_exe = host_exe_path()?;
    let bin_path = service_bin_path(&host_exe, &spec.name);

    let sc = ScManager::connect(SC_MANAGER_ALL_ACCESS)?;
    let wname = wide(&spec.name);
    let wdisplay = wide(if spec.display_name.trim().is_empty() {
        &spec.name
    } else {
        &spec.display_name
    });
    let wbin = wide(&bin_path);
    let deps = double_null_list(&[]);

    let account = spec.account.trim();
    let waccount = wide(if account.is_empty() { "LocalSystem" } else { account });
    let wpass = if account.is_empty() {
        None
    } else {
        Some(wide(&spec.password))
    };

    let h = unsafe {
        CreateServiceW(
            sc.0,
            wname.as_ptr(),
            wdisplay.as_ptr(),
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            spec.start_kind.code(),
            SERVICE_ERROR_NORMAL,
            wbin.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            deps.as_ptr(),
            waccount.as_ptr(),
            wpass.as_ref().map(|p| p.as_ptr()).unwrap_or(std::ptr::null()),
        )
    };
    if h.is_null() {
        let code = unsafe { GetLastError() };
        let msg = if code == 1073 {
            format!("服务 {} 已存在，请更换服务名或先卸载旧服务", spec.name)
        } else {
            WsmError::win32(code).message
        };
        return Err(WsmError { code, message: msg });
    }
    let svc = ScService(h);

    // Apply description / delayed auto-start / config; roll back on failure.
    let res = (|| -> Result<()> {
        set_description(svc.0, &spec.description)?;
        if spec.delayed_auto {
            set_delayed(svc.0, true)?;
        }
        registry::write_host_config(&spec.name, cfg)?;
        Ok(())
    })();
    if let Err(e) = res {
        unsafe {
            DeleteService(svc.0);
        }
        let _ = registry::delete_host_config(&spec.name);
        return Err(e);
    }
    drop(svc);
    Ok(())
}

pub fn validate_service_name(name: &str) -> Result<()> {
    let t = name.trim();
    if t.is_empty() || t.len() > 128 {
        return Err(WsmError::other("服务名长度需在 1-128 个字符之间"));
    }
    if t != name {
        return Err(WsmError::other("服务名首尾不能有空格"));
    }
    for ch in name.chars() {
        if ch == '/' || ch == '\\' || ch.is_control() {
            return Err(WsmError::other("服务名不能包含 / \\ 或控制字符"));
        }
    }
    Ok(())
}

fn double_null_list(items: &[String]) -> Vec<u16> {
    let mut v: Vec<u16> = Vec::new();
    for it in items {
        let t = it.trim();
        if t.is_empty() {
            continue;
        }
        v.extend(t.encode_utf16());
        v.push(0);
    }
    v.push(0);
    if v.len() == 1 {
        v.push(0);
    }
    v
}

fn set_description(h: SC_HANDLE, description: &str) -> Result<()> {
    let wdesc = wide(description);
    let info = SERVICE_DESCRIPTIONW {
        lpDescription: wdesc.as_ptr() as *mut u16,
    };
    let ok = unsafe {
        ChangeServiceConfig2W(
            h,
            SERVICE_CONFIG_DESCRIPTION,
            &info as *const _ as *const std::ffi::c_void,
        )
    };
    if ok == 0 {
        Err(last_err())
    } else {
        Ok(())
    }
}

fn set_delayed(h: SC_HANDLE, delayed: bool) -> Result<()> {
    let info = SERVICE_DELAYED_AUTO_START_INFO {
        fDelayedAutostart: if delayed { 1 } else { 0 },
    };
    let ok = unsafe {
        ChangeServiceConfig2W(
            h,
            SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
            &info as *const _ as *const std::ffi::c_void,
        )
    };
    if ok == 0 {
        Err(last_err())
    } else {
        Ok(())
    }
}

/// Stop (if needed) and delete a service, including its WSM config and state.
pub fn remove_service(name: &str) -> Result<()> {
    let sc = ScManager::connect(SC_MANAGER_CONNECT)?;
    if let Ok(svc) = sc.open(name, SERVICE_QUERY_STATUS) {
        if let Ok(sp) = query_status(svc.0) {
            if sp.dwCurrentState != STATE_STOPPED {
                drop(svc);
                let _ = stop_service(name);
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(25);
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    let st = service_state(name).map(|(s, _)| s).unwrap_or(STATE_STOPPED);
                    if st == STATE_STOPPED {
                        break;
                    }
                    if std::time::Instant::now() > deadline {
                        return Err(WsmError::other(
                            "服务未能在 25 秒内停止，已取消删除；请稍后重试",
                        ));
                    }
                }
            }
        }
    }
    let svc = sc.open(name, SERVICE_DELETE | SERVICE_QUERY_STATUS)?;
    let ok = unsafe { DeleteService(svc.0) };
    if ok == 0 {
        return Err(map_service_err(unsafe { GetLastError() }, name));
    }
    drop(svc);
    let _ = registry::delete_host_config(name);
    registry::remove_run_state(name);
    Ok(())
}

/// Apply SCM-level generic properties (works for both native and hosted services).
pub fn apply_generic_edit(edit: &GenericEdit) -> Result<()> {
    let sc = ScManager::connect(SC_MANAGER_CONNECT)?;
    let svc = sc.open(
        &edit.name,
        SERVICE_CHANGE_CONFIG_ACCESS | SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS,
    )?;
    let wdisplay = wide(if edit.display_name.trim().is_empty() {
        &edit.name
    } else {
        &edit.display_name
    });
    let deps = double_null_list(&edit.dependencies);
    let account = edit.account.trim();
    let (waccount, wpass) = if edit.keep_account {
        (None, None)
    } else if account.is_empty() || account.eq_ignore_ascii_case("LocalSystem") {
        (Some(wide("LocalSystem")), None)
    } else {
        (Some(wide(account)), if edit.password.is_empty() { None } else { Some(wide(&edit.password)) })
    };
    let ok = unsafe {
        ChangeServiceConfigW(
            svc.0,
            SERVICE_NO_CHANGE,
            edit.start_kind.code(),
            SERVICE_NO_CHANGE,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            deps.as_ptr(),
            waccount.as_ref().map(|a| a.as_ptr()).unwrap_or(std::ptr::null()),
            wpass.as_ref().map(|p| p.as_ptr()).unwrap_or(std::ptr::null()),
            wdisplay.as_ptr(),
        )
    };
    if ok == 0 {
        return Err(map_service_err(unsafe { GetLastError() }, &edit.name));
    }
    set_description(svc.0, &edit.description)?;
    set_delayed(svc.0, edit.delayed_auto && edit.start_kind == StartKind::Auto)?;
    Ok(())
}

/// Update only the wrapper config JSON for a service.
pub fn save_host_config(name: &str, cfg: &HostConfig) -> Result<()> {
    if cfg.app_path.trim().is_empty() {
        return Err(WsmError::other("应用程序路径不能为空"));
    }
    registry::write_host_config(name, cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_name_validation() {
        assert!(validate_service_name("MyService").is_ok());
        assert!(validate_service_name("服务-01_test").is_ok());
        assert!(validate_service_name("").is_err());
        assert!(validate_service_name(" leading").is_err());
        assert!(validate_service_name("a\\b").is_err());
        assert!(validate_service_name("a/b").is_err());
        assert!(validate_service_name(&"x".repeat(129)).is_err());
    }

    #[test]
    fn service_bin_path_is_quoted() {
        let p = service_bin_path("C:\\Program Files\\WSM\\wsm-host.exe", "Demo Svc");
        assert_eq!(p, "\"C:\\Program Files\\WSM\\wsm-host.exe\" run \"Demo Svc\"");
        assert!(hosted_bin_path(&p));
        assert!(!hosted_bin_path("\"C:\\Windows\\System32\\svchost.exe\" -k netsvcs"));
    }
}
