//! Config tab and modal dialogs (install wizard, generic edit, confirm).

use wsm_core::model::*;

use crate::backend::BackendAction;
use crate::fonts::FontKind;
use crate::screens::AppInfo;
use crate::theme::*;
use crate::ui::*;
use crate::view::*;

// ---------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------
fn label_of(ui: &mut Ui<'_>, x: f32, y: f32, label: &str) {
    ui.text(x, y, FontKind::Body, 12.5, alpha(TEXT_DIM, 0.95), label);
}

#[allow(clippy::too_many_arguments)]
fn field(ui: &mut Ui<'_>, id: &str, label: &str, value: &mut String, x: f32, y: f32, w: f32, placeholder: &'static str, mono: bool) -> bool {
    label_of(ui, x, y, label);
    ui.text_input(id, value, Rect::new(x, y + 18.0, w, 36.0), InputOpts { placeholder, mono, ..Default::default() })
}

fn draw_panel_frame(ui: &mut Ui<'_>, panel: Rect, accent: C) -> bool {
    // Returns true when the close button was clicked.
    ui.glow_box(panel, alpha(accent, 0.35), 34.0, 0.35, 14.0);
    ui.rect(panel, rgb(8, 15, 27), 14.0);
    ui.rect_grad(Rect::new(panel.x + 1.0, panel.y + 1.0, panel.w - 2.0, 70.0), alpha(accent, 0.09), alpha(accent, 0.0), 12.0);
    ui.rect_border(panel, [0.0; 4], alpha(accent, 0.55), 1.2, 14.0);
    // brackets
    let c = 20.0;
    let t = 2.0;
    let col = alpha(accent, 0.95);
    ui.rect(Rect::new(panel.x + 2.0, panel.y + 2.0, c, t), col, 1.0);
    ui.rect(Rect::new(panel.x + 2.0, panel.y + 2.0, t, c), col, 1.0);
    ui.rect(Rect::new(panel.right() - 2.0 - c, panel.y + 2.0, c, t), col, 1.0);
    ui.rect(Rect::new(panel.right() - 2.0 - t, panel.y + 2.0, t, c), col, 1.0);
    ui.rect(Rect::new(panel.x + 2.0, panel.bottom() - 2.0 - t, c, t), col, 1.0);
    ui.rect(Rect::new(panel.x + 2.0, panel.bottom() - 2.0 - c, t, c), col, 1.0);
    ui.rect(Rect::new(panel.right() - 2.0 - c, panel.bottom() - 2.0 - t, c, t), col, 1.0);
    ui.rect(Rect::new(panel.right() - 2.0 - t, panel.bottom() - 2.0 - c, t, c), col, 1.0);
    // close button
    let close = Rect::new(panel.right() - 46.0, panel.y + 10.0, 34.0, 30.0);
    ui.glyph_button("modal:close", close, "×", BtnKind::Danger, true, 19.0)
}

fn error_banner(ui: &mut Ui<'_>, r: Rect, msg: &str) {
    ui.rect(r, alpha(RED, 0.12), 6.0);
    ui.rect_border(r, [0.0; 4], alpha(RED, 0.6), 1.0, 6.0);
    ui.rect(Rect::new(r.x, r.y + 4.0, 3.0, r.h - 8.0), RED, 1.5);
    ui.text_wrap(r.x + 14.0, r.y + 5.0, FontKind::Body, 13.5, rgb(255, 170, 184), msg, r.w - 26.0, 2);
}

// ---------------------------------------------------------------------------
// Config tab
// ---------------------------------------------------------------------------
pub fn draw_config(ui: &mut Ui<'_>, v: &mut View, viewport: Rect, detail: &ServiceDetail) {
    let tab = 1usize;
    ui.scroll_begin("cfg", viewport, v.content_h[tab], &mut v.content_scroll[tab]);
    ui.push_clip(Rect::new(viewport.x, viewport.y, viewport.w - 2.0, viewport.h));
    let off = v.content_scroll[tab];
    let x = viewport.x;
    let w = viewport.w - 14.0;
    let mut y = viewport.y + 4.0 - off;

    if !detail.hosted {
        let card = Rect::new(x, y, w, 150.0);
        ui.panel(card, CYAN);
        ui.section_title(card.x + 16.0, card.y + 16.0, CYAN, "原生服务", "NATIVE SERVICE");
        ui.text_wrap(
            card.x + 16.0,
            card.y + 54.0,
            FontKind::Body,
            13.0,
            TEXT_DIM,
            "原生服务没有 WSM 宿主运行配置（退出策略、日志重定向、停止序列等）。可在“概览”页点击“编辑基础属性”修改显示名、描述、启动类型、运行账户与依赖；或将该程序部署为 WSM 宿主服务以获得完整能力。",
            card.w - 32.0,
            3,
        );
        if ui.button("cfg:editbasic", Rect::new(card.x + 16.0, card.y + 104.0, 150.0, 32.0), "编辑基础属性", "", BtnKind::Ghost, true) {
            v.modal = Some(Modal::Edit(EditDraft::from_detail(detail)));
        }
        v.content_h[tab] = 170.0;
        ui.pop_clip();
        return;
    }

    let Some(form_ok) = v.cfg_form.as_ref().map(|_| ()) else {
        ui.text(x, y + 20.0, FontKind::Body, 13.0, TEXT_DIM, "正在加载运行配置…");
        ui.pop_clip();
        return;
    };
    let _ = form_ok;

    // ---- header row ----
    ui.section_title(x, y + 10.0, CYAN, "运行配置", "RUNTIME CONFIG");
    let save_r = Rect::new(x + w - 148.0, y + 2.0, 148.0, 38.0);
    let reset_r = Rect::new(save_r.x - 8.0 - 96.0, y + 2.0, 96.0, 38.0);
    // dirty indicator
    let (dtxt, dcol) = if v.cfg_dirty { ("● 有未保存的修改 · 保存后需重启服务生效", AMBER) } else { ("已与服务端配置同步 · 修改在重启服务后生效", TEXT_FAINT) };
    ui.text(x + 170.0, y + 12.0, FontKind::Body, 13.0, alpha(dcol, 0.95), dtxt);

    if ui.button("cfg:reset", reset_r, "重置", "RESET", BtnKind::Ghost, !v.cfg_dirty) {
        if let Some(base) = &v.cfg_base {
            v.cfg_form = Some(CfgForm::from_config(base));
        }
        v.cfg_dirty = false;
        v.cfg_error = None;
    }
    let save_clicked = ui.button("cfg:save", save_r, "保存配置", "APPLY", BtnKind::Primary, v.cfg_dirty);
    if save_clicked {
        if let (Some(form), Some(base)) = (v.cfg_form.as_ref(), v.cfg_base.as_ref()) {
            match form.to_config(base) {
                Ok(cfg) => {
                    v.cfg_error = None;
                    v.cmds.push(UiCmd::Action(BackendAction::SaveConfig { name: detail.name.clone(), config: cfg }));
                    v.last_burst = (save_r.x, save_r.y, save_r.w, save_r.h);
                }
                Err(e) => {
                    v.cfg_error = Some(e);
                    v.cmds.push(UiCmd::Toast(ToastKind::Err, "配置校验失败，请查看页面上方的错误提示".into()));
                }
            }
        }
    }
    y += 50.0;
    if let Some(err) = &v.cfg_error {
        let msg = err.clone();
        error_banner(ui, Rect::new(x, y, w, 48.0), &msg);
        y += 58.0;
    }

    let base_cfg = v.cfg_base.clone().unwrap_or_default();
    let form = v.cfg_form.as_mut().unwrap();
    let mut dirty = false;
    let pad = 16.0;
    let full_w = w - 2.0 * pad;
    let col_gap = 16.0;
    let col_w = (full_w - col_gap) * 0.5;
    let c0 = x + pad;
    let c1 = c0 + col_w + col_gap;

    // ================= 1. PROCESS =================
    {
        // Dynamic height: 3 fixed rows + the environment variable editor.
        let env_y = y + 46.0 + 60.0 * 3.0;
        let env_h = 118.0;
        let h = (env_y - y) + 24.0 + env_h + 14.0;
        ui.panel(Rect::new(x, y, w, h), CYAN);
        ui.section_title(c0, y + 14.0, CYAN, "启动", "PROCESS");
        let fy = y + 46.0;
        if field(ui, "cfg:app_path", "可执行文件路径", &mut form.app_path, c0, fy, full_w, "C:\\path\\to\\app.exe", true) {
            dirty = true;
        }
        let fy2 = fy + 60.0;
        if field(ui, "cfg:app_args", "程序参数", &mut form.app_args, c0, fy2, col_w, "命令行参数", true) {
            dirty = true;
        }
        if field(ui, "cfg:app_dir", "工作目录", &mut form.app_dir, c1, fy2, col_w, "留空则使用可执行文件所在目录", true) {
            dirty = true;
        }
        let fy3 = fy2 + 60.0;
        // priority stepper
        label_of(ui, c0, fy3, "进程优先级");
        let prio_labels = ["NORMAL 正常", "IDLE 空闲", "BELOW 低于正常", "ABOVE 高于正常", "HIGH 高", "REALTIME 实时"];
        let pr = Rect::new(c0, fy3 + 18.0, col_w, 36.0);
        let dir = ui.stepper("cfg:priority", pr, prio_labels[form.priority.min(5) as usize], true);
        if dir != 0 {
            form.priority = (form.priority as i32 + dir).rem_euclid(6) as u32;
            dirty = true;
        }
        if field(ui, "cfg:affinity", "CPU 亲和掩码（十六进制，留空 = 全部处理器）", &mut form.affinity, c1, fy3, col_w, "例如 F 或 3", true) {
            dirty = true;
        }
        // Environment variables: multi-line editor, one KEY=VALUE per line.
        label_of(ui, c0, env_y, "附加环境变量（每行一个，格式 KEY=VALUE；以 # 开头的行为注释）");
        if ui.text_area(
            "cfg:env",
            &mut form.env_text,
            Rect::new(c0, env_y + 22.0, full_w, env_h),
            TextAreaOpts {
                placeholder: "HTTP_PROXY=http://127.0.0.1:7890\nMODE=prod\n# 以 # 开头的行为注释，空行会被忽略",
                mono: true,
            },
        ) {
            dirty = true;
        }
        y += h + 14.0;
    }

    // ================= 2. EXIT POLICY =================
    {
        let h = 290.0;
        ui.panel(Rect::new(x, y, w, h), MAGENTA);
        ui.section_title(c0, y + 14.0, MAGENTA, "退出与重启", "EXIT POLICY");
        let fy = y + 46.0;
        label_of(ui, c0, fy, "默认退出动作（未被退出码规则覆盖时）");
        let mut ex = form.exit_default;
        if ui.segmented(
            "cfg:exit_default",
            Rect::new(c0, fy + 18.0, 470.0, 36.0),
            &[(ExitAction::Restart, "重启 RESTART"), (ExitAction::Ignore, "忽略 IGNORE"), (ExitAction::Exit, "退出 EXIT")],
            &mut ex,
        ) {
            form.exit_default = ex;
            dirty = true;
        }
        // explanation to the right
        let ex_txt = match form.exit_default {
            ExitAction::Restart => "进程退出后自动重新拉起（受节流窗口与重启延迟约束）",
            ExitAction::Ignore => "进程退出后服务正常停止，不向 SCM 报错",
            ExitAction::Exit => "进程退出后服务以应用退出码停止并向 SCM 报错",
        };
        ui.text_clip(c0 + 486.0, fy + 28.0, FontKind::Body, 13.0, alpha(TEXT_DIM, 0.95), ex_txt, full_w - 486.0);
        let fy2 = fy + 60.0;
        if field(ui, "cfg:throttle", "节流窗口（毫秒）：进程运行不足该时长即退出视为异常退出", &mut form.throttle, c0, fy2, col_w, "1500", true) {
            dirty = true;
        }
        if field(ui, "cfg:restart_delay", "初始重启延迟（毫秒）：退避起点；关闭退避时为快速退出的固定延迟", &mut form.restart_delay, c1, fy2, col_w, "1500", true) {
            dirty = true;
        }
        let fy3 = fy2 + 60.0;
        if field(ui, "cfg:exit_overrides", "按退出码覆盖（退出码=restart|ignore|exit，多组用 ; 分隔）", &mut form.exit_overrides, c0, fy3, full_w, "3=exit;1=ignore", true) {
            dirty = true;
        }
        // ---- exponential backoff for abnormal exits ----
        let fy4 = fy3 + 60.0;
        if ui.checkbox("cfg:backoff", c0 + 2.0, fy4 + 26.0, &mut form.backoff, "启用指数退避（异常退出按倍率递增延迟）") {
            dirty = true;
        }
        let fx = c0 + 330.0;
        let fw = 120.0;
        label_of(ui, fx, fy4, "退避倍率");
        let factor_labels = ["×2", "×3", "×4", "×5", "×6", "×7", "×8", "×9", "×10"];
        let cur_factor = form.backoff_factor.clamp(2, 10);
        let dirf = ui.stepper(
            "cfg:backoff_factor",
            Rect::new(fx, fy4 + 18.0, fw, 36.0),
            factor_labels[(cur_factor - 2) as usize],
            true,
        );
        if dirf != 0 {
            let idx = (cur_factor - 2) as i32;
            form.backoff_factor = ((idx + dirf).rem_euclid(9) + 2) as u32;
            dirty = true;
        }
        let rem_x = fx + fw + 16.0;
        let rem_w = ((c0 + full_w - rem_x - 16.0) / 2.0).floor();
        if field(ui, "cfg:backoff_max", "退避上限（毫秒）", &mut form.backoff_max, rem_x, fy4, rem_w, "60000", true) {
            dirty = true;
        }
        if field(ui, "cfg:backoff_reset", "稳定重置（秒）：连续运行超过该时长计数清零", &mut form.backoff_reset, rem_x + rem_w + 16.0, fy4, rem_w, "60", true) {
            dirty = true;
        }
        y += h + 14.0;
    }

    // ================= 3. STOP SEQUENCE =================
    {
        let h = 152.0;
        ui.panel(Rect::new(x, y, w, h), VIOLET);
        ui.section_title(c0, y + 14.0, VIOLET, "停止方式", "STOP SEQUENCE（按顺序依次尝试，均带超时）");
        let fy = y + 48.0;
        // Four checkboxes spread across the row.

        let mut cx = c0;
        // Manual expansion to keep borrow checker happy with individual fields.
        if ui.checkbox("cfg:stop_console", cx, fy + 10.0, &mut form.stop_console, "控制台信号 Ctrl+Break") {
            dirty = true;
        }
        cx += full_w * 0.27;
        if ui.checkbox("cfg:stop_window", cx, fy + 10.0, &mut form.stop_window, "关闭窗口 WM_CLOSE") {
            dirty = true;
        }
        cx += full_w * 0.23;
        if ui.checkbox("cfg:stop_thread", cx, fy + 10.0, &mut form.stop_thread, "线程退出 WM_QUIT") {
            dirty = true;
        }
        cx += full_w * 0.23;
        if ui.checkbox("cfg:stop_terminate", cx, fy + 10.0, &mut form.stop_terminate, "强制终止 Job") {
            dirty = true;
        }
        let fy2 = fy + 38.0;
        let three_w = (full_w - 2.0 * col_gap) / 3.0;
        if field(ui, "cfg:stop_console_ms", "控制台信号等待（毫秒）", &mut form.stop_console_ms, c0, fy2, three_w, "3000", true) {
            dirty = true;
        }
        if field(ui, "cfg:stop_window_ms", "窗口关闭等待（毫秒）", &mut form.stop_window_ms, c0 + three_w + col_gap, fy2, three_w, "2000", true) {
            dirty = true;
        }
        if field(ui, "cfg:stop_thread_ms", "线程退等待（毫秒）", &mut form.stop_thread_ms, c0 + 2.0 * (three_w + col_gap), fy2, three_w, "2000", true) {
            dirty = true;
        }
        y += h + 14.0;
    }

    // ================= 4. LOGGING =================
    {
        let h = 326.0;
        ui.panel(Rect::new(x, y, w, h), CYAN);
        ui.section_title(c0, y + 14.0, CYAN, "日志与轮转", "LOGGING");
        let fy = y + 46.0;
        if field(ui, "cfg:stdout", "STDOUT 重定向路径（留空 = 丢弃）", &mut form.stdout, c0, fy, col_w, "C:\\ProgramData\\WSM\\logs\\<svc>\\stdout.log", true) {
            dirty = true;
        }
        if field(ui, "cfg:stderr", "STDERR 重定向路径（留空 = 丢弃）", &mut form.stderr, c1, fy, col_w, "C:\\ProgramData\\WSM\\logs\\<svc>\\stderr.log", true) {
            dirty = true;
        }
        let fy2 = fy + 60.0;
        if field(ui, "cfg:stdin", "STDIN 输入文件（留空 = 无输入）", &mut form.stdin, c0, fy2, col_w, "可选：输入重定向文件", true) {
            dirty = true;
        }
        // checkboxes (right column)
        let mut bx = c1;
        if ui.checkbox("cfg:rotate", bx, fy2 + 26.0, &mut form.rotate, "启用轮转") {
            dirty = true;
        }
        bx += 122.0;
        if ui.checkbox("cfg:rotate_online", bx, fy2 + 26.0, &mut form.rotate_online, "在线轮转") {
            dirty = true;
        }
        bx += 122.0;
        if ui.checkbox("cfg:timestamps", bx, fy2 + 26.0, &mut form.timestamps, "时间戳前缀") {
            dirty = true;
        }
        let fy3 = fy2 + 60.0;
        let three_w = (full_w - 2.0 * col_gap) / 3.0;
        if field(ui, "cfg:rotate_mb", "单个日志上限（MB）", &mut form.rotate_mb, c0, fy3, three_w, "4", true) {
            dirty = true;
        }
        if field(ui, "cfg:rotate_keep", "保留历史份数", &mut form.rotate_keep, c0 + three_w + col_gap, fy3, three_w, "5", true) {
            dirty = true;
        }
        if field(ui, "cfg:rotate_seconds", "定时轮转（秒，0 = 关闭）", &mut form.rotate_seconds, c0 + 2.0 * (three_w + col_gap), fy3, three_w, "0", true) {
            dirty = true;
        }
        y += h + 14.0;
    }

    // ================= 5. HOOKS =================
    {
        let h = 180.0;
        ui.panel(Rect::new(x, y, w, h), VIOLET);
        ui.section_title(c0, y + 14.0, VIOLET, "生命周期钩子", "HOOKS（cmd /C 执行，可留空）");
        let fy = y + 46.0;
        if field(ui, "cfg:hook_pre_start", "启动前 pre-start", &mut form.hook_pre_start, c0, fy, col_w, "例如 echo starting >> C:\\log.txt", true) {
            dirty = true;
        }
        if field(ui, "cfg:hook_post_start", "启动后 post-start", &mut form.hook_post_start, c1, fy, col_w, "", true) {
            dirty = true;
        }
        let fy2 = fy + 60.0;
        if field(ui, "cfg:hook_pre_stop", "停止前 pre-stop", &mut form.hook_pre_stop, c0, fy2, col_w, "", true) {
            dirty = true;
        }
        if field(ui, "cfg:hook_post_stop", "停止后 post-stop", &mut form.hook_post_stop, c1, fy2, col_w, "", true) {
            dirty = true;
        }
        y += h + 14.0;
    }
    let _ = base_cfg;

    if dirty {
        v.cfg_dirty = true;
    }
    let bottom = (y + off) - viewport.y;
    v.content_h[tab] = bottom.max(viewport.h + 10.0);
    let max_off2 = (v.content_h[tab] - viewport.h).max(0.0);
    v.content_scroll[tab] = v.content_scroll[tab].clamp(0.0, max_off2);
    ui.pop_clip();
}

// ---------------------------------------------------------------------------
// Modal dispatch
// ---------------------------------------------------------------------------
pub fn draw_modal(ui: &mut Ui<'_>, v: &mut View, info: &AppInfo<'_>) {
    let Some(mut modal) = v.modal.take() else {
        return;
    };
    let closed = match &mut modal {
        Modal::Install(d) => draw_install(ui, v, d),
        Modal::Edit(d) => draw_edit(ui, v, d),
        Modal::Confirm(d) => draw_confirm(ui, v, d),
    };
    let _ = info;
    if !closed {
        v.modal = Some(modal);
    }
}

fn modal_panel(ui: &Ui<'_>, w: f32, h: f32) -> Rect {
    let (vw, vh) = ui.vp;
    let avail_h = vh - TITLEBAR_H - STATUSBAR_H;
    let w = w.min(vw - 60.0);
    let h = h.min(avail_h - 30.0);
    Rect::new(((vw - w) * 0.5).round(), TITLEBAR_H + ((avail_h - h) * 0.5).round().max(8.0), w, h)
}

fn modal_header(ui: &mut Ui<'_>, panel: Rect, accent: C, title: &str, sub: &str) -> bool {
    let closed = draw_panel_frame(ui, panel, accent);
    ui.text(panel.x + 28.0, panel.y + 18.0, FontKind::BodyBold, 20.5, rgb(240, 248, 255), title);
    let tw = ui.measure(FontKind::BodyBold, 20.5, title);
    ui.text(panel.x + 28.0 + tw + 12.0, panel.y + 26.0, FontKind::Head, 12.0, alpha(accent, 0.9), sub);
    ui.rect(Rect::new(panel.x + 28.0, panel.y + 56.0, panel.w - 56.0, 1.0), alpha(accent, 0.22), 0.0);
    closed
}

// ---------------------------------------------------------------------------
// Install wizard
// ---------------------------------------------------------------------------
fn draw_install(ui: &mut Ui<'_>, v: &mut View, d: &mut InstallDraft) -> bool {
    let panel = modal_panel(ui, 920.0, 760.0);
    if ui.input.keys.contains(&Key::Escape) && !d.busy {
        return true;
    }
    if modal_header(ui, panel, CYAN, "部署宿主服务", "DEPLOY HOSTED SERVICE") && !d.busy {
        return true;
    }
    let px = panel.x + 28.0;
    let pw = panel.w - 56.0;

    // ---- step indicator ----
    let steps = [("01", "程序与身份"), ("02", "退出、退避与日志"), ("03", "确认部署")];
    let stp_w = pw / 3.0;
    for (i, (num, label)) in steps.iter().enumerate() {
        let sx = px + i as f32 * stp_w;
        let active = i == d.step;
        let done = i < d.step;
        let col = if active { CYAN_SOFT } else if done { GREEN } else { TEXT_FAINT };
        ui.text(sx, panel.y + 72.0, FontKind::Head, 15.0, alpha(col, 0.95), num);
        ui.text(sx + 28.0, panel.y + 71.0, if active { FontKind::BodyBold } else { FontKind::Body }, 14.0, alpha(col, 0.95), label);
        ui.rect(Rect::new(sx, panel.y + 96.0, stp_w - 12.0, 2.0), alpha(col, if active { 0.95 } else { 0.25 }), 1.0);
        if active {
            ui.glow_box(Rect::new(sx, panel.y + 96.0, stp_w - 12.0, 2.0), alpha(CYAN, 0.6), 8.0, 0.5, 1.0);
        }
        if i < 2 {
            ui.text(sx + stp_w - 16.0, panel.y + 71.0, FontKind::Head, 14.0, alpha(TEXT_FAINT, 0.6), "›");
        }
    }

    let top = panel.y + 110.0;
    let content_bottom = panel.bottom() - 66.0;
    let gap = 16.0;
    let col_w = (pw - gap) * 0.5;
    let c0 = px;
    let c1 = px + col_w + gap;

    // error banner
    let mut content_top = top;
    if let Some(err) = d.error.clone() {
        error_banner(ui, Rect::new(px, top, pw, 48.0), &err);
        content_top += 58.0;
    }

    match d.step {
        0 => {
            let mut y = content_top + 2.0;
            label_of(ui, c0, y, "服务名（Windows 服务键名，唯一）");
            if ui.text_input("ins:name", &mut d.name, Rect::new(c0, y + 18.0, col_w, 36.0), InputOpts { placeholder: "例如 MyAppDaemon", mono: true, ..Default::default() }) {
                d.sync_name();
                d.error = None;
            }
            label_of(ui, c1, y, "显示名称");
            if ui.text_input("ins:display", &mut d.display, Rect::new(c1, y + 18.0, col_w, 36.0), InputOpts { placeholder: "服务的友好名称", ..Default::default() }) {
                d.display_dirty = true;
            }
            y += 62.0;
            if field(ui, "ins:desc", "描述（写入服务描述）", &mut d.desc, c0, y, pw, "这个服务做什么？", false) {
                d.error = None;
            }
            y += 62.0;
            label_of(ui, c0, y, "可执行文件（将被 WSM 宿主托管）");
            let exe_w = pw - 108.0;
            if ui.text_input("ins:exe", &mut d.exe, Rect::new(c0, y + 18.0, exe_w, 36.0), InputOpts { placeholder: "C:\\path\\to\\app.exe", mono: true, ..Default::default() }) {
                d.error = None;
            }
            // The native picker runs on a worker thread (see App::handle_cmd), so
            // its own Esc/Enter key handling can never reach this modal.
            let picking = v.file_dialog_open;
            if ui.button(
                "ins:browse",
                Rect::new(c0 + pw - 100.0, y + 18.0, 100.0, 36.0),
                if picking { "选择中…" } else { "浏览…" },
                "",
                BtnKind::Ghost,
                !picking,
            ) && !picking
            {
                v.cmds.push(UiCmd::PickExe);
            }
            y += 62.0;
            if field(ui, "ins:args", "程序参数", &mut d.args, c0, y, pw, "命令行参数，可留空", true) {
                d.error = None;
            }
            y += 62.0;
            if field(ui, "ins:dir", "工作目录", &mut d.dir, c0, y, pw, "留空则使用可执行文件所在目录", true) {
                d.error = None;
            }
            y += 62.0;
            label_of(ui, c0, y, "启动类型");
            ui.segmented(
                "ins:start",
                Rect::new(c0, y + 18.0, 300.0, 36.0),
                &[(StartKind::Auto, "自动"), (StartKind::Manual, "手动"), (StartKind::Disabled, "禁用")],
                &mut d.start_kind,
            );
            let dc = Rect::new(c0 + 310.0, y + 18.0, 140.0, 36.0);
            ui.checkbox("ins:delayed", dc.x + 4.0, dc.cy(), &mut d.delayed, "延迟自动启动");
            label_of(ui, c1, y, "运行账户");
            ui.segmented("ins:acct", Rect::new(c1, y + 18.0, 300.0, 36.0), &[(false, "LocalSystem"), (true, "自定义账户")], &mut d.account_custom);
            y += 62.0;
            if d.account_custom {
                if field(ui, "ins:user", "用户名（DOMAIN\\user 或 .\\user）", &mut d.account, c0, y, col_w, "例如 .\\svc_user", true) {
                    d.error = None;
                }
                label_of(ui, c1, y, "密码");
                ui.text_input("ins:pwd", &mut d.password, Rect::new(c1, y + 18.0, col_w, 36.0), InputOpts { placeholder: "账户密码", password: true, ..Default::default() });
            }
            let _ = content_bottom;
        }
        1 => {
            let mut y = content_top + 2.0;
            // ---- exit action + exponential backoff ----
            if ui.checkbox("ins:backoff", c0 + 2.0, y + 10.0, &mut d.backoff, "启用指数退避（异常退出按倍率递增延迟，稳定运行后重置）") {
                d.error = None;
            }
            y += 32.0;
            label_of(ui, c0, y, "默认退出动作");
            let mut ex = d.exit_default;
            if ui.segmented(
                "ins:exit",
                Rect::new(c0, y + 18.0, col_w, 36.0),
                &[(ExitAction::Restart, "重启 RESTART"), (ExitAction::Ignore, "忽略 IGNORE"), (ExitAction::Exit, "退出 EXIT")],
                &mut ex,
            ) {
                d.exit_default = ex;
                d.error = None;
            }
            label_of(ui, c1, y, "退避倍率（连续异常退出时每次乘以该倍数）");
            let factor_labels = ["×2", "×3", "×4", "×5", "×6", "×7", "×8", "×9", "×10"];
            let cur_factor = d.backoff_factor.clamp(2, 10);
            let dirf = ui.stepper(
                "ins:backoff_factor",
                Rect::new(c1, y + 18.0, 200.0, 36.0),
                factor_labels[(cur_factor - 2) as usize],
                true,
            );
            if dirf != 0 {
                let idx = (cur_factor - 2) as i32;
                d.backoff_factor = ((idx + dirf).rem_euclid(9) + 2) as u32;
                d.error = None;
            }
            y += 62.0;
            if field(ui, "ins:throttle", "节流窗口（毫秒）：运行不足该时长退出视为异常", &mut d.throttle, c0, y, col_w, "1500", true) {
                d.error = None;
            }
            if field(ui, "ins:delay", "初始重启延迟（毫秒）：退避起点", &mut d.restart_delay, c1, y, col_w, "1500", true) {
                d.error = None;
            }
            y += 60.0;
            if field(ui, "ins:bmax", "退避上限（毫秒）", &mut d.backoff_max, c0, y, col_w, "60000", true) {
                d.error = None;
            }
            if field(ui, "ins:breset", "稳定重置（秒）：连续运行超过后计数清零", &mut d.backoff_reset, c1, y, col_w, "60", true) {
                d.error = None;
            }
            y += 60.0;
            // ---- logs ----
            label_of(ui, c0, y, "STDOUT 日志路径（留空 = 丢弃输出）");
            if ui.text_input("ins:stdout", &mut d.stdout, Rect::new(c0, y + 18.0, col_w, 36.0), InputOpts { placeholder: "stdout.log 路径", mono: true, ..Default::default() }) {
                d.paths_dirty = true;
            }
            label_of(ui, c1, y, "STDERR 日志路径（留空 = 丢弃输出）");
            if ui.text_input("ins:stderr", &mut d.stderr, Rect::new(c1, y + 18.0, col_w, 36.0), InputOpts { placeholder: "stderr.log 路径", mono: true, ..Default::default() }) {
                d.paths_dirty = true;
            }
            y += 60.0;
            let mut bx = c0 + 2.0;
            if ui.checkbox("ins:rotate", bx, y + 12.0, &mut d.rotate, "启用日志轮转") {
                d.error = None;
            }
            bx += 150.0;
            if ui.checkbox("ins:online", bx, y + 12.0, &mut d.rotate_online, "在线轮转") {
                d.error = None;
            }
            bx += 126.0;
            if ui.checkbox("ins:ts", bx, y + 12.0, &mut d.timestamps, "每行添加时间戳") {
                d.error = None;
            }
            bx += 180.0;
            ui.checkbox("ins:startnow", bx, y + 12.0, &mut d.start_now, "安装完成后立即启动");
            y += 34.0;
            if field(ui, "ins:rotmb", "单个日志上限（MB）", &mut d.rotate_mb, c0, y, col_w, "4", true) {
                d.error = None;
            }
            if field(ui, "ins:rotkeep", "保留历史份数", &mut d.rotate_keep, c1, y, col_w, "5", true) {
                d.error = None;
            }
            y += 60.0;
            // ---- environment variables: multi-line editor, one KEY=VALUE per line ----
            label_of(ui, c0, y, "附加环境变量（每行一个，格式 KEY=VALUE；以 # 开头的行为注释）");
            if ui.text_area(
                "ins:env",
                &mut d.env_text,
                Rect::new(c0, y + 22.0, pw, 104.0),
                TextAreaOpts {
                    placeholder: "HTTP_PROXY=http://127.0.0.1:7890\nMODE=prod\n# 以 # 开头的行为注释，空行会被忽略",
                    mono: true,
                },
            ) {
                d.error = None;
            }
        }
        _ => {
            let y = content_top + 2.0;
            let card = Rect::new(px, y, pw, content_bottom - y - 6.0);
            ui.rect(card, alpha(INSET, 0.9), 8.0);
            ui.rect_border(card, [0.0; 4], alpha(CYAN, 0.25), 1.0, 8.0);
            let rows: Vec<(&str, String)> = vec![
                ("服务名", d.name.trim().to_string()),
                ("显示名称", if d.display.trim().is_empty() { d.name.trim().to_string() } else { d.display.trim().to_string() }),
                ("可执行文件", d.exe.trim().to_string()),
                ("程序参数", if d.args.trim().is_empty() { "（无）".into() } else { d.args.trim().to_string() }),
                ("工作目录", if d.dir.trim().is_empty() { "（程序所在目录）".into() } else { d.dir.trim().to_string() }),
                ("启动类型", format!("{}{}", d.start_kind.label(), if d.delayed && d.start_kind == StartKind::Auto { " + 延迟自动" } else { "" })),
                ("运行账户", if d.account_custom { d.account.trim().to_string() } else { "LocalSystem".into() }),
                ("退出策略", format!("{} · 节流 {}ms · 初始 {}ms", d.exit_default.label(), d.throttle.trim(), d.restart_delay.trim())),
                (
                    "退避策略",
                    if d.backoff {
                        format!(
                            "开启 · ×{} · 上限 {}ms · 稳定 {}s 后重置",
                            d.backoff_factor.clamp(2, 10),
                            d.backoff_max.trim(),
                            d.backoff_reset.trim()
                        )
                    } else {
                        "关闭（快速退出按初始延迟固定等待）".to_string()
                    },
                ),
                ("环境变量", {
                    let items: Vec<&str> = d
                        .env_text
                        .lines()
                        .map(|l| l.trim())
                        .filter(|l| !l.is_empty() && !l.starts_with('#'))
                        .collect();
                    if items.is_empty() { "（无）".to_string() } else { items.join("  ") }
                }),
                ("日志", format!("轮转 {}MB × {} · {} · {}", d.rotate_mb.trim(), d.rotate_keep.trim(), if d.rotate { "开" } else { "关" }, d.stdout.trim())),
                ("安装后", if d.start_now { "立即启动并进入宿主守护".into() } else { "保持停止状态".into() }),
            ];
            let mut ry = card.y + 14.0;
            for (k, val) in rows {
                ui.text(card.x + 18.0, ry + 1.0, FontKind::Body, 13.5, alpha(TEXT_FAINT, 1.0), k);
                ui.text_clip(card.x + 104.0, ry, FontKind::Mono, 12.5, if k == "服务名" { CYAN_SOFT } else { TEXT }, &val, card.w - 122.0);
                ry += 29.0;
            }
            ui.text(card.x + 18.0, card.bottom() - 30.0, FontKind::Mono, 11.0, alpha(CYAN, 0.55), ">>> 提交后将注册 Windows 服务并写入宿主配置与执行计划，可随时在界面中修改或卸载");
            let _ = content_bottom;
        }
    }

    // ---- footer ----
    let fy = panel.bottom() - 54.0;
    ui.rect(Rect::new(panel.x + 28.0, fy - 8.0, pw, 1.0), alpha(CYAN, 0.16), 0.0);
    let mut close = false;
    if ui.button("ins:cancel", Rect::new(px, fy + 6.0, 96.0, 36.0), "取消", "", BtnKind::Subtle, !d.busy) {
        close = true;
    }
    // step dots right side hint
    let hint_offset = match d.step {
        0 => 160.0,
        1 => 160.0 + 8.0 + 100.0,
        _ => 200.0,
    };
    ui.text_right(panel.right() - 28.0 - hint_offset - 14.0, fy + 16.0, FontKind::Mono, 10.5, alpha(TEXT_FAINT, 0.9), &format!("STEP {}/3", d.step + 1));

    if d.step < 2 {
        if d.step > 0 {
            if ui.button("ins:prev", Rect::new(panel.right() - 28.0 - 160.0 - 8.0 - 100.0, fy + 6.0, 100.0, 36.0), "上一步", "", BtnKind::Ghost, !d.busy) {
                d.step -= 1;
                d.error = None;
            }
        }
        let next_r = Rect::new(panel.right() - 28.0 - 160.0, fy + 6.0, 160.0, 36.0);
        if ui.button("ins:next", next_r, "下一步", "NEXT", BtnKind::Primary, !d.busy) {
            let step = d.step;
            if d.validate_step(step, &v.services) {
                d.step = step + 1;
                d.error = None;
                v.cmds.push(UiCmd::Glitch(0.2));
            }
        }
    } else {
        let r = Rect::new(panel.right() - 28.0 - 200.0, fy + 6.0, 200.0, 36.0);
        if ui.button("ins:deploy", r, if d.busy { "部署中…" } else { "安装并部署" }, "DEPLOY", BtnKind::Primary, !d.busy) {
            match d.build_spec() {
                Ok(spec) => {
                    d.busy = true;
                    d.error = None;
                    let start_now = d.start_now;
                    v.cmds.push(UiCmd::Action(BackendAction::Install { spec, start_now }));
                    v.last_burst = (r.x + r.w * 0.5, r.y + r.h * 0.5, 10.0, 10.0);
                    v.cmds.push(UiCmd::Glitch(0.4));
                }
                Err(e) => d.error = Some(e),
            }
        }
    }
    close
}

// ---------------------------------------------------------------------------
// Generic edit modal
// ---------------------------------------------------------------------------
fn draw_edit(ui: &mut Ui<'_>, v: &mut View, d: &mut EditDraft) -> bool {
    let panel = modal_panel(ui, 720.0, 560.0);
    if ui.input.keys.contains(&Key::Escape) && !d.busy {
        return true;
    }
    if modal_header(ui, panel, VIOLET, "编辑基础属性", &format!("EDIT SERVICE · {}", d.name)) && !d.busy {
        return true;
    }
    let px = panel.x + 28.0;
    let pw = panel.w - 56.0;
    let gap = 16.0;
    let col_w = (pw - gap) * 0.5;
    let c0 = px;
    let c1 = px + col_w + gap;
    let mut y = panel.y + 74.0;
    if let Some(err) = d.error.clone() {
        error_banner(ui, Rect::new(px, y, pw, 48.0), &err);
        y += 58.0;
    }
    label_of(ui, c0, y, "显示名称");
    ui.text_input("edit:display", &mut d.display, Rect::new(c0, y + 18.0, col_w, 36.0), InputOpts::default());
    label_of(ui, c1, y, "服务依赖（多个用逗号分隔）");
    ui.text_input("edit:deps", &mut d.deps, Rect::new(c1, y + 18.0, col_w, 36.0), InputOpts { mono: true, placeholder: "例如 Tcpip, Dnscache", ..Default::default() });
    y += 64.0;
    label_of(ui, c0, y, "描述");
    ui.text_input("edit:desc", &mut d.description, Rect::new(c0, y + 18.0, pw, 36.0), InputOpts::default());
    y += 64.0;
    label_of(ui, c0, y, "启动类型");
    ui.segmented(
        "edit:start",
        Rect::new(c0, y + 18.0, 330.0, 36.0),
        &[(StartKind::Auto, "自动"), (StartKind::Manual, "手动"), (StartKind::Disabled, "禁用")],
        &mut d.start_kind,
    );
    let dc = Rect::new(c0 + 346.0, y + 18.0, 150.0, 36.0);
    ui.checkbox("edit:delayed", dc.x + 2.0, dc.cy(), &mut d.delayed, "延迟自动启动");
    y += 64.0;
    label_of(ui, c0, y, "运行账户");
    ui.segmented("edit:acct", Rect::new(c0, y + 18.0, 330.0, 36.0), &[(false, "LocalSystem"), (true, "自定义账户")], &mut d.account_custom);
    y += 64.0;
    if d.account_custom {
        label_of(ui, c0, y, "用户名（DOMAIN\\user 或 .\\user）");
        ui.text_input("edit:user", &mut d.account, Rect::new(c0, y + 18.0, col_w, 36.0), InputOpts { mono: true, placeholder: ".\\svc_user", ..Default::default() });
        label_of(ui, c1, y, "密码（保留原密码需重新填写；LocalSystem 无需密码）");
        ui.text_input("edit:pwd", &mut d.password, Rect::new(c1, y + 18.0, col_w, 36.0), InputOpts { password: true, ..Default::default() });
        y += 64.0;
    }
    if d.start_kind != StartKind::Auto {
        ui.text(px, y, FontKind::Body, 13.0, alpha(AMBER, 0.92), "提示：仅“自动”启动类型支持延迟自动启动；切换启动类型可能影响系统服务行为，请谨慎操作。");
    }

    let fy = panel.bottom() - 56.0;
    ui.rect(Rect::new(panel.x + 28.0, fy - 8.0, pw, 1.0), alpha(VIOLET, 0.2), 0.0);
    let mut close = false;
    if ui.button("edit:cancel", Rect::new(px, fy + 8.0, 96.0, 36.0), "取消", "", BtnKind::Subtle, !d.busy) {
        close = true;
    }
    if ui.button("edit:save", Rect::new(panel.right() - 28.0 - 160.0, fy + 8.0, 160.0, 36.0), if d.busy { "保存中…" } else { "保存修改" }, "APPLY", BtnKind::Primary, !d.busy) {
        if d.account_custom && d.account.trim().is_empty() {
            d.error = Some("自定义账户需要填写用户名".into());
        } else {
            d.busy = true;
            d.error = None;
            v.cmds.push(UiCmd::Action(BackendAction::ApplyEdit(d.to_edit())));
        }
    }
    close
}

// ---------------------------------------------------------------------------
// Confirm modal
// ---------------------------------------------------------------------------
fn draw_confirm(ui: &mut Ui<'_>, v: &mut View, c: &mut ConfirmDraft) -> bool {
    let panel = modal_panel(ui, 560.0, 320.0);
    if ui.input.keys.contains(&Key::Escape) && !c.busy {
        return true;
    }
    let accent = if c.danger { RED } else { CYAN };
    if modal_header(ui, panel, accent, &c.title, if c.danger { "DANGER ZONE" } else { "CONFIRM ACTION" }) && !c.busy {
        return true;
    }
    let px = panel.x + 28.0;
    let pw = panel.w - 56.0;
    let mut y = panel.y + 76.0;
    let mh = ui.text_wrap(px, y, FontKind::BodyBold, 16.5, TEXT, &c.message, pw, 2);
    y += mh + 8.0;
    let dh = ui.text_wrap(px, y, FontKind::Body, 13.5, TEXT_DIM, &c.detail, pw, 3);
    y += dh + 10.0;
    if let Some(err) = c.error.clone() {
        error_banner(ui, Rect::new(px, y, pw, 46.0), &err);
        y += 54.0;
    }
    let mut purge_changed = false;
    if let ConfirmAction::Uninstall { purge_logs, .. } = &mut c.action {
        purge_changed = ui.checkbox("confirm:purge", px, y + 10.0, purge_logs, "同时删除该服务的日志目录（不可恢复）");
    }
    let _ = (purge_changed, y);

    let fy = panel.bottom() - 56.0;
    ui.rect(Rect::new(panel.x + 28.0, fy - 8.0, pw, 1.0), alpha(accent, 0.2), 0.0);
    let mut close = false;
    if ui.button("confirm:cancel", Rect::new(px, fy + 8.0, 100.0, 36.0), "取消", "", BtnKind::Subtle, !c.busy) {
        close = true;
    }
    let cr = Rect::new(panel.right() - 28.0 - 180.0, fy + 8.0, 180.0, 36.0);
    if ui.button("confirm:ok", cr, if c.busy { "执行中…" } else { &c.confirm_label }, "", if c.danger { BtnKind::Magenta } else { BtnKind::Primary }, !c.busy) {
        c.busy = true;
        c.error = None;
        let action = match &c.action {
            ConfirmAction::Uninstall { name, purge_logs } => BackendAction::Uninstall { name: name.clone(), purge_logs: *purge_logs },
            ConfirmAction::Stop { name } => BackendAction::Stop(name.clone()),
        };
        v.cmds.push(UiCmd::Action(action));
        v.last_burst = (cr.x + cr.w * 0.5, cr.y + cr.h * 0.5, 10.0, 10.0);
        v.cmds.push(UiCmd::Glitch(if c.danger { 0.6 } else { 0.3 }));
    }
    close
}
