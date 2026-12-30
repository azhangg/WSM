use std::path::PathBuf;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegGetValueW, RegSetValueExW, HKEY,
    HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, REG_SZ, RRF_RT_REG_SZ,
};

use crate::error::{wide, Result, WsmError};
use crate::model::{HostConfig, RunState};

const VALUE_NAME: &str = "Wsm";

pub fn service_params_key(service: &str) -> String {
    format!("SYSTEM\\CurrentControlSet\\Services\\{service}\\Parameters")
}

/// Root data directory: `%ProgramData%\WSM`.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\ProgramData"));
    base.join("WSM")
}

pub fn logs_root() -> PathBuf {
    data_dir().join("logs")
}

pub fn log_dir(service: &str) -> PathBuf {
    logs_root().join(service)
}

pub fn state_dir() -> PathBuf {
    data_dir().join("state")
}

pub fn state_path(service: &str) -> PathBuf {
    state_dir().join(format!("{service}.json"))
}

/// Read the raw JSON config stored for a service.
pub fn read_config_json(service: &str) -> Option<String> {
    unsafe {
        let key = wide(&service_params_key(service));
        let value = wide(VALUE_NAME);
        let mut size: u32 = 0;
        let rc = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        );
        if rc != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize / 2) + 1];
        let mut size2 = (buf.len() * 2) as u32;
        let rc = RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut size2,
        );
        if rc != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

pub fn read_host_config(service: &str) -> Option<HostConfig> {
    let raw = read_config_json(service)?;
    match serde_json::from_str::<HostConfig>(&raw) {
        Ok(mut cfg) => {
            cfg.version = cfg.version.max(1);
            Some(cfg)
        }
        Err(_) => None,
    }
}

/// Store the JSON config under the service's Parameters key.
pub fn write_host_config(service: &str, cfg: &HostConfig) -> Result<()> {
    let json = serde_json::to_string(cfg).map_err(|e| WsmError::other(e.to_string()))?;
    write_config_json(service, &json)
}

pub fn write_config_json(service: &str, json: &str) -> Result<()> {
    unsafe {
        let key_path = wide(&service_params_key(service));
        let mut key: HKEY = std::ptr::null_mut();
        let rc = RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            key_path.as_ptr(),
            0,
            std::ptr::null_mut(),
            0,
            KEY_ALL_ACCESS,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        );
        if rc != ERROR_SUCCESS {
            return Err(WsmError::win32(rc));
        }
        let value = wide(VALUE_NAME);
        let data = wide(json);
        let bytes = ((data.len() - 1) * 2) as u32; // exclude trailing NUL
        let rc = RegSetValueExW(
            key,
            value.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr() as *const u8,
            bytes,
        );
        RegCloseKey(key);
        if rc != ERROR_SUCCESS {
            return Err(WsmError::win32(rc));
        }
        Ok(())
    }
}

pub fn delete_host_config(service: &str) -> Result<()> {
    unsafe {
        let key = wide(&service_params_key(service));
        let value = wide(VALUE_NAME);
        let rc = RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), value.as_ptr());
        if rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(WsmError::win32(rc))
        }
    }
}

// ---------------------------------------------------------------------------
// Runtime state files (written by wsm-host, read by the GUI)
// ---------------------------------------------------------------------------

pub fn read_run_state(service: &str) -> Option<RunState> {
    let text = std::fs::read_to_string(state_path(service)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_run_state(service: &str, state: &RunState) {
    let dir = state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = state_path(service);
    let tmp = path.with_extension("json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(state) {
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn remove_run_state(service: &str) {
    let _ = std::fs::remove_file(state_path(service));
}

/// Append a line to the host's own diagnostic log for a service.
pub fn host_log(service: &str, line: &str) {
    let dir = log_dir(service);
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("host.log");
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "[{stamp}] {line}");
    }
}

/// Read at most the last `max_bytes` of a file and split it into lines.
pub fn tail_lines(path: &std::path::Path, max_bytes: u64, max_lines: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(max_bytes);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut buf = Vec::with_capacity((len - start).min(max_bytes) as usize);
    if f.read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| l.trim_end_matches('\r').to_string())
        .collect();
    if start > 0 && !lines.is_empty() {
        // The first line may be partial - drop it.
        lines.remove(0);
    }
    if lines.len() > max_lines {
        lines.drain(..lines.len() - max_lines);
    }
    lines
}
