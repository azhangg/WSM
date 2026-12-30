//! WSM — neon-service-grid: cyberpunk Windows service manager.
//! No arguments: launches the GPU-rendered GUI. With arguments: NSSM-style CLI.

#![windows_subsystem = "windows"]

mod app;
mod backend;
mod fonts;
mod gfx;
mod platform;
mod screens;
mod screens_form;
mod theme;
mod ui;
mod view;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // CLI mode (anything that is not a GUI flag), plus --help / --version.
    if !args.is_empty() && !args[0].starts_with("--") {
        platform::attach_parent_console();
        let code = wsm_core::cli::run_cli(&args);
        std::process::exit(code);
    }
    if let Some(first) = args.first() {
        if first == "--help" || first == "-h" || first == "--version" || first == "-V" {
            platform::attach_parent_console();
            let sub = if first == "--version" || first == "-V" { "version" } else { "help" };
            std::process::exit(wsm_core::cli::run_cli(&[sub.to_string()]));
        }
    }

    // GUI mode.
    let mut screenshot: Option<PathBuf> = None;
    let mut demo = app::DemoOptions::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => {
                screenshot = args.get(i + 1).map(PathBuf::from);
                i += 2;
            }
            "--demo-select" => {
                demo.select = args.get(i + 1).cloned();
                i += 2;
            }
            "--demo-tab" => {
                demo.tab = args.get(i + 1).and_then(|v| v.parse().ok());
                i += 2;
            }
            "--demo-modal" => {
                demo.modal = args.get(i + 1).cloned();
                i += 2;
            }
            "--demo-logstream" => {
                demo.log_stream = args.get(i + 1).and_then(|v| v.parse().ok());
                i += 2;
            }
            _ => i += 1,
        }
    }

    if !platform::is_admin() {
        // Relaunch elevated; UAC prompt is shown by Windows.
        let params = args.join(" ");
        if platform::relaunch_elevated(&params) {
            return;
        }
        platform::show_error_box("WSM", "WSM 需要管理员权限才能管理 Windows 服务。");
        return;
    }

    let event_loop = match winit::event_loop::EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            platform::show_error_box("WSM", &format!("初始化事件循环失败：{e}"));
            return;
        }
    };
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
    let mut app = app::App::new(screenshot, demo);
    if let Err(e) = event_loop.run_app(&mut app) {
        platform::show_error_box("WSM", &format!("图形界面异常退出：{e}"));
    }
}
