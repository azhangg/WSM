//! WSM service host: wraps an arbitrary executable as a Windows service.
//!
//! Invocation:
//!   wsm-host.exe run <ServiceName>   (started by the Service Control Manager)
//!   wsm-host.exe cli <args...>       (development helper, forwards to wsm-core CLI)

mod logsink;
mod service;
mod supervisor;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("WSM host — 由 Windows 服务控制管理器通过 `wsm-host.exe run <服务名>` 启动");
        std::process::exit(2);
    }
    if args[0] == "cli" {
        let code = wsm_core::cli::run_cli(&args[1..]);
        std::process::exit(code);
    }
    if args[0].eq_ignore_ascii_case("run") && args.len() >= 2 {
        let name = &args[1];
        let err = service::dispatch(name);
        if err != 0 {
            eprintln!(
                "WSM host: 无法连接到服务控制管理器 (Win32 {}). 该程序只能由 SCM 启动。",
                err
            );
            std::process::exit(1);
        }
        return;
    }
    eprintln!("WSM host: 未知参数。用法: wsm-host.exe run <服务名>");
    std::process::exit(2);
}
