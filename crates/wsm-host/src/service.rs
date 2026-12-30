//! Windows service plumbing: ServiceMain, control handler, status reporting.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows_sys::Win32::Foundation::{
    ERROR_SERVICE_SPECIFIC_ERROR, NO_ERROR, WIN32_ERROR,
};
use windows_sys::Win32::System::Services::{
    RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW,
    SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE,
    SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING, SERVICE_START_PENDING,
    SERVICE_STATUS, SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_STOP_PENDING,
    SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
};
use windows_sys::Win32::System::Threading::CreateEventW;
use wsm_core::error::wide;

static STATUS_HANDLE: AtomicIsize = AtomicIsize::new(0);
static STOP_EVENT: AtomicIsize = AtomicIsize::new(0);
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static CURRENT_STATE: AtomicU32 = AtomicU32::new(SERVICE_START_PENDING);
static CHECKPOINT: AtomicU32 = AtomicU32::new(0);

pub fn stop_requested() -> bool {
    STOP_REQUESTED.load(Ordering::SeqCst)
}

/// Report the service status to the SCM.
pub fn set_status(state: u32, win32_exit: u32, specific_exit: u32, wait_hint: u32) {
    let handle = STATUS_HANDLE.load(Ordering::SeqCst) as SERVICE_STATUS_HANDLE;
    if handle.is_null() {
        return;
    }
    CURRENT_STATE.store(state, Ordering::SeqCst);
    let checkpoint = if state == SERVICE_RUNNING || state == SERVICE_STOPPED {
        CHECKPOINT.store(0, Ordering::SeqCst);
        0
    } else {
        CHECKPOINT.fetch_add(1, Ordering::SeqCst) + 1
    };
    let accepted = if state == SERVICE_RUNNING {
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
    } else {
        0
    };
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: accepted,
        dwWin32ExitCode: win32_exit,
        dwServiceSpecificExitCode: specific_exit,
        dwCheckPoint: checkpoint,
        dwWaitHint: wait_hint,
    };
    unsafe {
        SetServiceStatus(handle, &status);
    }
}

extern "system" fn handler(
    control: u32,
    _event_type: u32,
    _event_data: *mut std::ffi::c_void,
    _context: *mut std::ffi::c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            if !STOP_REQUESTED.swap(true, Ordering::SeqCst) {
                let ev = STOP_EVENT.load(Ordering::SeqCst) as windows_sys::Win32::Foundation::HANDLE;
                if !ev.is_null() {
                    unsafe {
                        windows_sys::Win32::System::Threading::SetEvent(ev);
                    }
                }
                set_status(SERVICE_STOP_PENDING, 0, 0, 30000);
            }
        }
        SERVICE_CONTROL_INTERROGATE => {
            let state = CURRENT_STATE.load(Ordering::SeqCst);
            set_status(state, 0, 0, 0);
        }
        _ => {}
    }
    NO_ERROR
}

pub extern "system" fn service_main(_argc: u32, _argv: *mut windows_sys::core::PWSTR) {
    let name = crate::supervisor::service_name_from_cmdline();
    if name.is_empty() {
        return;
    }
    let wname = wide(&name);
    let handle = unsafe { RegisterServiceCtrlHandlerExW(wname.as_ptr(), Some(handler), std::ptr::null()) };
    if handle.is_null() {
        return;
    }
    STATUS_HANDLE.store(handle as isize, Ordering::SeqCst);
    let ev = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    STOP_EVENT.store(ev as isize, Ordering::SeqCst);
    set_status(SERVICE_START_PENDING, 0, 0, 10000);

    let exit = crate::supervisor::run(&name, ev);
    let (win32_exit, specific) = if exit.failed {
        (ERROR_SERVICE_SPECIFIC_ERROR, exit.code)
    } else {
        (0u32, 0u32)
    };
    set_status(SERVICE_STOPPED, win32_exit as WIN32_ERROR, specific, 0);
}

/// Entry point used when SCM starts the process. Blocks until the service stops.
pub fn dispatch(service_name: &str) -> u32 {
    let wname = wide(service_name);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: wname.as_ptr() as *mut u16,
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW {
            lpServiceName: std::ptr::null_mut(),
            lpServiceProc: None,
        },
    ];
    unsafe {
        let ok = StartServiceCtrlDispatcherW(table.as_ptr());
        if ok == 0 {
            windows_sys::Win32::Foundation::GetLastError()
        } else {
            0
        }
    }
}
