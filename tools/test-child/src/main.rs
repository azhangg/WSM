//! Test child process for WSM end-to-end tests.
//!
//! Options:
//!   --crash-after <secs>   exit with code 3 after N seconds
//!   --exit-after <secs>    exit with code 0 after N seconds
//!   --code <n>             exit code used by --crash-after (default 3)
//!   --ignore-ctrlc         ignore Ctrl+C (forces the host to fall back)
//!   --spam <ms>            emit a stdout line every N ms (default 1000)
//!   --stderr               also emit messages on stderr

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::BOOL;
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

static STOP: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn ctrl_handler(_ctrl_type: u32) -> BOOL {
    STOP.store(true, Ordering::SeqCst);
    1
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut crash_after: Option<f64> = None;
    let mut exit_after: Option<f64> = None;
    let mut code: u32 = 3;
    let mut ignore_ctrlc = false;
    let mut spam_ms: u64 = 1000;
    let mut use_stderr = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--crash-after" => {
                crash_after = args.get(i + 1).and_then(|v| v.parse().ok());
                i += 2;
            }
            "--exit-after" => {
                exit_after = args.get(i + 1).and_then(|v| v.parse().ok());
                i += 2;
            }
            "--code" => {
                code = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(3);
                i += 2;
            }
            "--ignore-ctrlc" => {
                ignore_ctrlc = true;
                i += 1;
            }
            "--spam" => {
                spam_ms = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(1000);
                i += 2;
            }
            "--stderr" => {
                use_stderr = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    unsafe {
        if !ignore_ctrlc {
            SetConsoleCtrlHandler(Some(ctrl_handler), 1);
        }
    }
    println!("wsm-test-child online pid={}", std::process::id());
    println!("args: {}", args.join(" "));
    let started = Instant::now();
    let mut tick: u64 = 0;
    let mut last_line = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let elapsed = started.elapsed().as_secs_f64();
        if last_line.elapsed() >= Duration::from_millis(spam_ms) {
            tick += 1;
            let line = format!(
                "heartbeat #{tick} elapsed={elapsed:.1}s pid={}",
                std::process::id()
            );
            println!("{line}");
            if use_stderr {
                eprintln!("warn: {line}");
            }
            last_line = Instant::now();
        }
        if STOP.load(Ordering::SeqCst) {
            println!("received ctrl+c -> graceful exit");
            std::thread::sleep(Duration::from_millis(120));
            std::process::exit(0);
        }
        if let Some(t) = crash_after {
            if elapsed >= t {
                println!("simulating crash with code {code}");
                std::process::exit(code as i32);
            }
        }
        if let Some(t) = exit_after {
            if elapsed >= t {
                println!("completed normally");
                std::process::exit(0);
            }
        }
    }
}
