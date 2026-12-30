use std::fmt;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Diagnostics::Debug::{
    FormatMessageW, FORMAT_MESSAGE_FROM_SYSTEM, FORMAT_MESSAGE_IGNORE_INSERTS,
};

/// Unified error type carrying the Win32 error code when available.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsmError {
    pub code: u32,
    pub message: String,
}

impl WsmError {
    pub fn win32(code: u32) -> Self {
        Self {
            code,
            message: format_win32(code),
        }
    }

    pub fn last() -> Self {
        Self::win32(unsafe { GetLastError() })
    }

    pub fn other(msg: impl Into<String>) -> Self {
        Self {
            code: 0,
            message: msg.into(),
        }
    }
}

impl fmt::Display for WsmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.code != 0 {
            write!(f, "{} (Win32 {})", self.message, self.code)
        } else {
            write!(f, "{}", self.message)
        }
    }
}

impl std::error::Error for WsmError {}

pub type Result<T> = std::result::Result<T, WsmError>;

/// Encode a Rust string as a NUL terminated UTF-16 buffer.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Read a NUL terminated UTF-16 string from a raw pointer. Null yields an empty string.
pub unsafe fn pwstr_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *p.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
}

pub fn format_win32(code: u32) -> String {
    unsafe {
        let mut buf = [0u16; 640];
        let len = FormatMessageW(
            FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
            std::ptr::null(),
            code,
            0x0400, // MAKELANGID(LANG_NEUTRAL, SUBLANG_DEFAULT)
            buf.as_mut_ptr(),
            buf.len() as u32,
            std::ptr::null(),
        );
        if len == 0 {
            return format!("Win32 错误 {code}");
        }
        String::from_utf16_lossy(&buf[..len as usize])
            .trim()
            .to_string()
    }
}
