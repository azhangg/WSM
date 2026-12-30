use std::collections::HashMap;
use std::time::Instant;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::model::ProcStats;

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

/// One raw process sample: total CPU time (100ns units) and working set bytes.
pub fn sample_process_raw(pid: u32) -> Option<(u64, u64)> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut creation: FILETIME = std::mem::zeroed();
        let mut exit: FILETIME = std::mem::zeroed();
        let mut kernel: FILETIME = std::mem::zeroed();
        let mut user: FILETIME = std::mem::zeroed();
        let ok = GetProcessTimes(h, &mut creation, &mut exit, &mut kernel, &mut user);
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok2 = GetProcessMemoryInfo(h, &mut pmc, pmc.cb);
        CloseHandle(h);
        if ok == 0 || ok2 == 0 {
            return None;
        }
        Some((ft_to_u64(kernel) + ft_to_u64(user), pmc.WorkingSetSize as u64))
    }
}

/// Keeps the previous sample per PID to compute CPU usage deltas.
#[derive(Default)]
pub struct CpuMeter {
    last: HashMap<u32, (u64, Instant)>,
}

impl CpuMeter {
    pub fn sample(&mut self, pid: u32) -> Option<ProcStats> {
        let (cpu, ws) = sample_process_raw(pid)?;
        let now = Instant::now();
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1) as f32;
        let pct = if let Some((prev_cpu, prev_t)) = self.last.get(&pid) {
            let dt = now.duration_since(*prev_t).as_secs_f64();
            if dt > 0.05 {
                let dcpu = cpu.saturating_sub(*prev_cpu) as f64 / 1e7; // seconds
                ((dcpu / dt) * 100.0 / cores as f64) as f32
            } else {
                0.0
            }
        } else {
            0.0
        };
        self.last.insert(pid, (cpu, now));
        Some(ProcStats {
            cpu_pct: pct.clamp(0.0, 100.0),
            mem_mb: ws as f32 / (1024.0 * 1024.0),
        })
    }
}
