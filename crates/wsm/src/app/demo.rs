//! CLI launch intents and scripted demo/screenshot helpers.

use super::*;

/// Launch intent: used by CLI shortcuts (`wsm install`, `wsm edit [name]`, ...)
/// and by the scripted `--demo-*` flags for automated screenshots.
#[derive(Clone, Debug, Default)]
pub struct DemoOptions {
    pub select: Option<String>,
    pub tab: Option<usize>,
    pub modal: Option<String>,
    pub log_stream: Option<u8>,
    /// Fill the install wizard with sample data (screenshots only).
    pub prefill: bool,
}

/// Reads the `WSM_DEMO_CRT` debug env var (1 = full-window pulse, `title`/`big`/2 = title pulse).
pub(super) fn demo_crt_from_env() -> u8 {
    match std::env::var("WSM_DEMO_CRT") {
        Ok(v) if matches!(v.to_ascii_lowercase().as_str(), "title" | "big" | "2") => 2,
        Ok(_) => 1,
        Err(_) => 0,
    }
}

impl App {
    /// Scripted `--demo-*` launch-intent state machine (selection, tab, modal).
    pub(super) fn step_demo(&mut self) {
        // ---- launch intent: CLI shortcuts (`wsm install`, `wsm edit [name]`) and
        // scripted `--demo-*` states for automated screenshots ----
        if self.demo.select.is_some() || self.demo.tab.is_some() || self.demo.modal.is_some() {
            if self.demo_phase == 0 && self.frame_count >= 8 {
                let mut ready = true;
                let mut desired_select = self.demo.select.clone();
                if desired_select.is_none() && self.demo.modal.as_deref() == Some("edit") {
                    // `wsm edit` without a service name edits the first listed service.
                    if let Some(first) = self.view.visible.first().copied() {
                        desired_select = Some(self.view.services[first].name.clone());
                    } else if self.snapshot_arrived {
                        // Empty service list: nothing to edit.
                        self.demo_phase = 1;
                        ready = false;
                    } else {
                        ready = false; // wait for the first snapshot
                    }
                }
                if ready {
                    self.demo_phase = 1;
                    if let Some(name) = desired_select {
                        self.view.select(Some(name));
                    }
                    if let Some(tab) = self.demo.tab {
                        self.view.tab = tab.min(2);
                        self.view.tab_anim = tab.min(2) as f32;
                    }
                    if let Some(ls) = self.demo.log_stream {
                        self.view.log_stream = ls;
                    }
                }
            } else if self.demo_phase == 1 && self.frame_count >= 20 {
                let mut done = true;
                match self.demo.modal.as_deref() {
                    Some("install") => {
                        let mut d = if self.demo.prefill {
                            let mut d = InstallDraft::new();
                            d.name = "NeonWorker".into();
                            d.desc = "赛博朋克风后台任务宿主（WSM 托管示例）".into();
                            d.exe = std::env::current_exe()
                                .ok()
                                .and_then(|p| p.parent().map(|d| d.join("wsm-test-child.exe")))
                                .map(|p| p.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            d.args = "--spam 500 --stderr".into();
                            d.dir = std::env::current_exe()
                                .ok()
                                .and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned()))
                                .unwrap_or_default();
                            d.step = self.demo.tab.unwrap_or(0).min(2);
                            d.sync_name();
                            d
                        } else {
                            InstallDraft::new()
                        };
                        let _ = &mut d;
                        self.view.modal = Some(Modal::Install(d));
                    }
                    Some("edit") => {
                        let want = self.view.selected.clone();
                        let matching = match (&want, &self.view.detail) {
                            (Some(name), Some(detail)) => &detail.name == name,
                            _ => false,
                        };
                        if matching {
                            if let Some(detail) = &self.view.detail {
                                self.view.modal = Some(Modal::Edit(EditDraft::from_detail(detail)));
                            }
                        } else {
                            done = false;
                        }
                        if !done && self.frame_count > 200 {
                            self.view.push_toast(ToastKind::Info, "没有可编辑的服务：列表为空或服务不存在");
                            done = true;
                        }
                    }
                    Some("confirm") => {
                        if let Some(name) = self.view.selected.clone() {
                            self.view.modal = Some(Modal::Confirm(ConfirmDraft {
                                title: "卸载宿主服务".into(),
                                message: format!("确认停止并删除服务 {name} ？"),
                                detail: "将删除 Windows 服务注册、WSM 宿主配置与运行时状态；日志文件可选保留。".into(),
                                confirm_label: "确认卸载".into(),
                                danger: true,
                                action: ConfirmAction::Uninstall { name, purge_logs: false },
                                busy: false,
                                error: None,
                            }));
                        }
                    }
                    _ => {}
                }
                if done {
                    self.demo_phase = 2;
                }
            }
        }
    }

    /// Debug helper for visual verification: fire a CRT pulse every 0.4s.
    pub(super) fn maybe_fire_demo_crt(&mut self, dt: f32) {
        // Debug helper for visual verification: fire a CRT pulse every 0.4s.
        if self.demo_crt > 0 && (self.time / 0.4).floor() != ((self.time - dt).max(0.0) / 0.4).floor() {
            let seed = self.time * 13.0;
            if self.demo_crt == 2 {
                self.view.crt_title.trigger(0.44, 0.9, seed);
            } else {
                self.view.trigger_system_crt(0.95, seed);
            }
        }
    }
}
