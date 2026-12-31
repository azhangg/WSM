//! WSM — neon-service-grid: cyberpunk Windows service manager.
//! No arguments: launches the GPU-rendered GUI. With arguments: NSSM-style CLI.

#![windows_subsystem = "windows"]

mod app;
mod backend;
mod fonts;
mod fx;
mod gfx;
mod platform;
mod screens;
mod screens_form;
mod theme;
mod ui;
mod view;

use std::path::PathBuf;

/// Which GUI page (if any) a CLI invocation should open when it is missing its
/// required arguments, e.g. `wsm install` → deploy wizard, `wsm edit [name]` → edit modal.
fn cli_gui_intent(args: &[String]) -> Option<app::DemoOptions> {
    let first = args.first()?.as_str();
    let mut intent = app::DemoOptions::default();
    match first {
        "gui" => Some(intent),
        "install" if args.len() == 1 => {
            intent.modal = Some("install".into());
            Some(intent)
        }
        "edit" if args.len() == 1 => {
            intent.modal = Some("edit".into());
            Some(intent)
        }
        // `wsm edit <service>` (no further options) opens the edit dialog for it.
        "edit" if args.len() == 2 && !args[1].starts_with("--") => {
            intent.modal = Some("edit".into());
            intent.select = Some(args[1].clone());
            Some(intent)
        }
        // Commands that need a service name (or other parameters): with no
        // arguments at all, just open the main GUI window.
        "status" | "config" | "start" | "stop" | "restart" | "pause" | "continue"
        | "resume" | "remove" | "uninstall" | "delete" | "tail" | "set"
            if args.len() == 1 =>
        {
            Some(intent)
        }
        _ => None,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Commands without their required parameters open the matching GUI page.
    let launch_intent = cli_gui_intent(&args);
    // CLI mode (anything else that is not a GUI flag), plus --help / --version.
    if launch_intent.is_none() && !args.is_empty() && !args[0].starts_with("--") {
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
    let mut demo = launch_intent.unwrap_or_default();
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
                demo.prefill = true;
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
