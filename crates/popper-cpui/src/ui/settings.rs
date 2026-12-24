use crate::theme::{self, PillTone::*};
use crate::{app::PopperApp, bridge::UiEvent, platform};
use cpui::IconName;
use cpui::{KeyCode, Ui};
use popper_core::{action_sink::ActionEventSink, models::*, selection::SelectionMonitor};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ShortcutTarget {
    QuickAsk,
    Capture,
    Paste,
}

#[derive(Default)]
pub struct SettingsUiState {
    pub(crate) section: SettingsSection,
    pub(crate) page: ActionPage,
    search: String,
    action_search: String,
    auto_start: Option<bool>,
    pub(crate) recording_shortcut: Option<ShortcutTarget>,
    capture_color: Option<String>,
    confirm: Option<String>,
    pub status: String,
    pub dialog_error: String,
    pub info_notice: Option<String>,
    undo_filter: Option<(usize, FilteredApplication)>,
    pub(crate) provider: ProviderForm,
    pub(crate) action: Option<ActionDefinition>,
    filter_search: String,
    filter_app_id: String,
    filter_app_name: String,
    token: String,
    eudic: Option<bool>,
}
impl SettingsUiState {
    pub fn close(&mut self) {
        self.provider = ProviderForm::default();
        self.recording_shortcut = None;
        self.auto_start = None;
        self.capture_color = None;
        self.token.clear();
        self.filter_app_id.clear();
        self.filter_app_name.clear();
        self.confirm = None;
        self.action = None;
        self.dialog_error.clear();
        self.info_notice = None;
        self.undo_filter = None;
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum SettingsSection {
    #[default]
    General,
    Actions,
    Screen,
    Language,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum ActionPage {
    #[default]
    Actions,
    Result,
    Filter,
}

fn label(ui: &mut Ui<'_>, title: &str, detail: &str) {
    ui.column().w_fill().gap(3).children(|ui| {
        ui.text(title).font_semibold();
        ui.text(detail).text_sm().muted().w_fill();
    });
}
fn setting(ui: &mut Ui<'_>, title: &str, detail: &str, control: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().px(18).py(14).gap(8).children(|ui| {
        label(ui, title, detail);
        control(ui);
    });
}
fn card(ui: &mut Ui<'_>, body: impl FnOnce(&mut Ui<'_>)) {
    ui.column()
        .bg_surface()
        .bordered()
        .rounded(12)
        .w_fill()
        .gap(0)
        .children(body);
}
fn heading(ui: &mut Ui<'_>, title: &str, detail: &str) {
    ui.column().w_fill().gap(4).children(|ui| {
        ui.text(title).font_semibold().text_size(16);
        ui.text(detail).muted().text_sm();
    });
}
pub fn show(ui: &mut Ui<'_>, a: &mut PopperApp) {
    settings_content(ui, a);
}
fn settings_content(ui: &mut Ui<'_>, a: &mut PopperApp) {
    use SettingsSection::*;
    let p = theme::palette(ui);
    let t = ui.theme();
    if let Some(f) = a.settings_focus.take() {
        a.settings_ui.close();
        ui.close_dialog("add-provider");
        ui.close_dialog("add-filter-app");
        ui.close_dialog("delete-provider");
        ui.close_dialog("about-popper");
        a.settings_ui.search.clear();
        ui.close_dialog("action-editor");
        a.settings_ui.section = match f.as_str() {
            "actions" | "result" | "filter" => Actions,
            "screen" | "capture" => Screen,
            "translate" | "language" => Language,
            _ => General,
        };
        a.settings_ui.page = match f.as_str() {
            "result" => ActionPage::Result,
            "filter" => ActionPage::Filter,
            _ => ActionPage::Actions,
        };
    }
    let col_w = (ui.window_size().0 - 188. - 48.).min(620.).max(320.);
    let active_bg = p.accent_soft;
    let blue = t.accent;
    let focus_search = ui.shortcut_pressed(cpui::Shortcut::command('k'));
    if ui.input().preedit.is_empty()
        && !a.settings_ui.search.is_empty()
        && ui.take_key(cpui::Key::Escape)
    {
        a.settings_ui.search.clear();
    }
    ui.column().w_fill().h_fill().gap(0).children(|ui| {
        ui.row().w_fill().h(52).gap(0).bg_surface().children(|ui| {
            ui.row().w(188).px(16).gap(8).children(|ui| {
                theme::popper_icon(ui, 22.);
                ui.text("Popper").text_size(16).font_semibold();
            });
            ui.vertical_separator();
            ui.row().w_fill().px(20).gap(10).children(|ui| {
                ui.spacer();
                let (input, frame) = ui
                    .row()
                    .w(216)
                    .h(t.control_height)
                    .px(8)
                    .gap(5)
                    .items_center()
                    .bg(p.inset_bg)
                    .rounded_md()
                    .border(1., t.border)
                    .hover(|s| s.border(1., t.border_strong))
                    .focus_within(|s| s.border(1., t.accent))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Search)
                            .size(15)
                            .text_color(t.muted_foreground);

                        let input = theme::blinking_caret(ui, "settings-search", |ui| {
                            ui.text_input(&mut a.settings_ui.search)
                                .w_fill()
                                .unframed()
                                .placeholder("搜索设置…")
                                .response()
                        });
                        if !a.settings_ui.search.is_empty()
                            && ui
                                .button("清空搜索")
                                .icon(IconName::Close)
                                .icon_only()
                                .small()
                                .ghost()
                                .tooltip("清空搜索")
                                .clicked()
                        {
                            a.settings_ui.search.clear();
                        }
                        input
                    });
                if focus_search {
                    ui.focus(&input);
                } else {
                    theme::focus_input(ui, &frame, &input);
                }
            });
        });
        ui.separator();
        ui.row().w_fill().h_fill().gap(0).children(|ui| {
            ui.column()
                .w(188)
                .h_fill()
                .bg(t.surface)
                .px(12)
                .py(14)
                .gap(4)
                .children(|ui| {
                    for (section, page, icon, title) in [
                        (General, ActionPage::Actions, IconName::Settings, "通用"),
                        (Language, ActionPage::Actions, IconName::Globe, "语言"),
                        (Actions, ActionPage::Actions, IconName::Zap, "划词动作"),
                        (Actions, ActionPage::Result, IconName::Monitor, "动作浮窗"),
                        (Actions, ActionPage::Filter, IconName::Modules, "应用过滤"),
                        (Screen, ActionPage::Actions, IconName::Image, "截图"),
                    ] {
                        let active = section == a.settings_ui.section
                            && (section != Actions || page == a.settings_ui.page);
                        let row = ui.row().w_fill().px(12).py(8).gap(8).rounded_full();
                        let row = if active {
                            row.bg(active_bg)
                        } else {
                            row.hover(|s| s.bg(p.hover_bg))
                        };
                        let (_, response) = row.children_with_response(|ui| {
                            ui.icon(icon).size(17).text_color(if active {
                                blue
                            } else {
                                t.foreground
                            });
                            if active {
                                ui.text(title).font_medium().text_color(blue);
                            } else {
                                ui.text(title);
                            }
                        });
                        if response.clicked() && !active {
                            a.settings_ui.close();
                            a.settings_ui.section = section;
                            a.settings_ui.page = page;
                        }
                    }
                    ui.spacer();
                    ui.separator();
                    if ui
                        .button("关于 Popper")
                        .icon(IconName::Info)
                        .ghost()
                        .clicked()
                    {
                        ui.open_dialog("about-popper");
                    }
                    ui.row().px(12).children(|ui| {
                        ui.text(format!(
                            "v{}",
                            env!("POPPER_VERSION").trim_start_matches('v')
                        ))
                        .muted()
                        .text_sm();
                    });
                });
            ui.vertical_separator();
            ui.column()
                .w_fill()
                .h_fill()
                .bg(p.canvas_bg)
                .items_center()
                .gap(0)
                .children(|ui| {
                    search_results(ui, &mut a.settings_ui, col_w);
                    let mut dismiss_kind = None;
                    for (kind, msg) in [
                        (0u8, a.settings_guidance.as_deref().unwrap_or_default()),
                        (1u8, a.settings_ui.status.as_str()),
                        (2u8, a.settings_ui.info_notice.as_deref().unwrap_or_default()),
                    ] {
                        if msg.is_empty() {
                            continue;
                        }
                        let stripe = match kind {
                            0 => t.accent,
                            1 => t.danger,
                            _ => t.success,
                        };
                        let dismiss = ui
                            .row()
                            .w(col_w)
                            .mt(10)
                            .pr(8)
                            .gap(8)
                            .items_center()
                            .rounded_md()
                            .overflow_hidden()
                            .bg_surface()
                            .border(1., t.border)
                            .children(|ui| {
                                ui.column().w(3).h_fill().bg(stripe).children(|_| {});
                                ui.row()
                                    .w_fill()
                                    .py(6)
                                    .gap(8)
                                    .items_center()
                                    .children(|ui| {
                                        ui.text(msg).text_sm().w_fill().line_clamp(2);
                                        ui.button("关闭")
                                            .icon(IconName::Close)
                                            .icon_only()
                                            .small()
                                            .ghost()
                                            .tooltip("关闭")
                                            .clicked()
                                    })
                            });
                        if dismiss {
                            dismiss_kind = Some(kind);
                        }
                    }
                    match dismiss_kind {
                        Some(0) => a.settings_guidance = None,
                        Some(1) => a.settings_ui.status.clear(),
                        Some(_) => a.settings_ui.info_notice = None,
                        None => {}
                    }
                    ui.key((a.settings_ui.section, a.settings_ui.page), |ui| {
                        ui.scroll().w_fill().h_fill().children(|ui| {
                            ui.row().w_fill().gap(0).children(|ui| {
                                ui.spacer();
                                let gap = if a.settings_ui.section == Actions {
                                    16
                                } else {
                                    22
                                };
                                ui.column().w(col_w).py(26).gap(gap).children(|ui| {
                                    match a.settings_ui.section {
                                        General => {
                                            providers(ui, a);
                                            system(ui, a);
                                        }
                                        Actions => actions(ui, a),
                                        Screen => screen(ui, a),
                                        Language => translate(ui, a),
                                    }
                                });
                                ui.spacer();
                            });
                        });
                    });
                });
        });
    });
    ui.dialog("about-popper")
        .title("关于 Popper")
        .children(|ui| {
            ui.column().w(400).gap(12).children(|ui| {
                ui.row().gap(10).children(|ui| {
                    theme::popper_icon(ui, 36.);
                    ui.text(format!(
                        "Popper v{} · {}",
                        env!("POPPER_VERSION").trim_start_matches('v'),
                        platform::platform_name()
                    ))
                    .font_semibold();
                });
                ui.text("配置文件").font_medium();
                ui.text(a.settings.path().display())
                    .selectable()
                    .muted()
                    .w_fill();
                ui.text(format!(
                    "选区监听 · {}",
                    a.diagnostics.selection.as_deref().unwrap_or("运行正常")
                ))
                .w_fill();
                ui.separator();
                let confirm_quit = ui.local("about-confirm-quit", || false);
                if ui
                    .button(if confirm_quit {
                        "确认退出？"
                    } else {
                        "退出 Popper"
                    })
                    .icon(IconName::LogOut)
                    .danger()
                    .clicked()
                {
                    if confirm_quit {
                        ui.quit();
                    } else {
                        ui.local_mut("about-confirm-quit", || false, |c| *c = true);
                    }
                }
            });
        });
    if !ui.is_dialog_open("about-popper") {
        ui.local_mut("about-confirm-quit", || false, |c| *c = false);
    }
}
fn search_results(ui: &mut Ui<'_>, s: &mut SettingsUiState, width: f32) {
    use SettingsSection::*;
    let q = s.search.trim().to_lowercase();
    if q.is_empty() {
        return;
    }
    ui.flow().w(width).py(8).gap(6).children(|ui| {
        let mut found = false;
        for (name, keywords, section, page) in [
            (
                "AI 服务商",
                "provider api key 服务商 密钥",
                General,
                ActionPage::Actions,
            ),
            (
                "后台静默运行",
                "background 关闭主窗口时保持在后台运行",
                General,
                ActionPage::Actions,
            ),
            (
                "显示托盘图标",
                "system tray icon 系统托盘 Popper",
                General,
                ActionPage::Actions,
            ),
            (
                "监听权限",
                "permission accessibility 监听权限 权限",
                General,
                ActionPage::Actions,
            ),
            (
                "开机自启动",
                "autostart startup login 开机 自启动 登录",
                General,
                ActionPage::Actions,
            ),
            (
                "全局快捷键",
                "global shortcut hotkey quick ask 呼出",
                Actions,
                ActionPage::Actions,
            ),
            ("默认模型", "default ai model", Actions, ActionPage::Actions),
            (
                "划词动作",
                "selection actions 快捷提问",
                Actions,
                ActionPage::Actions,
            ),
            (
                "动作浮窗",
                "result window action popup",
                Actions,
                ActionPage::Result,
            ),
            (
                "应用过滤",
                "app filter application",
                Actions,
                ActionPage::Filter,
            ),
            (
                "默认语言",
                "default language translation 翻译 回复",
                Language,
                ActionPage::Actions,
            ),
            (
                "英文词典",
                "english dictionary",
                Language,
                ActionPage::Actions,
            ),
            (
                "欧路生词本",
                "eudic vocabulary token",
                Language,
                ActionPage::Actions,
            ),
            (
                "截图",
                "screenshot capture shortcut hotkey 快捷键 启动屏幕区域截图",
                Screen,
                ActionPage::Actions,
            ),
            (
                "贴图",
                "pin paste shortcut hotkey 快捷键 将剪贴板首张图片贴在屏幕上",
                Screen,
                ActionPage::Actions,
            ),
            ("标注颜色", "annotation color", Screen, ActionPage::Actions),
            ("线宽", "line width stroke", Screen, ActionPage::Actions),
        ] {
            if name.to_lowercase().contains(&q) || keywords.contains(&q) {
                found = true;
                if ui
                    .row()
                    .bg_muted()
                    .rounded_full()
                    .children(|ui| ui.button(name).ghost().small().clicked())
                {
                    s.close();
                    s.section = section;
                    s.page = page;
                    s.search.clear();
                }
            }
        }
        if !found {
            ui.text("没有匹配的设置").muted();
        }
    });
}
fn danger_link(ui: &mut Ui<'_>, text: &str, icon: IconName) -> bool {
    let mut t = ui.theme();
    t.accent = t.muted_foreground;
    t.accent_hover = t.danger;
    ui.with_theme(t, |ui| {
        if text.is_empty() {
            ui.button("删除")
                .icon(icon)
                .icon_only()
                .tooltip("删除")
                .link()
                .small()
                .clicked()
        } else {
            ui.button(text).icon(icon).link().small().clicked()
        }
    })
}
fn link(ui: &mut Ui<'_>, text: &str) -> bool {
    ui.button(text).link().small().clicked()
}
fn system(ui: &mut Ui<'_>, a: &mut PopperApp) {
    ui.column().w_fill().gap(0).children(|ui| {
        ui.column().w_fill().pb(10).children(|ui| {
            heading(ui, "系统与权限", "管理系统集成、权限授予及后台运行设置");
        });
        ui.separator();
        ui.row().w_fill().py(12).gap(8).children(|ui| {
            label(ui, "监听权限", "用于捕获屏幕内容与跨应用手势交互");
            if cfg!(target_os = "macos") && !a.diagnostics.trusted {
                theme::pill(ui, "未授权", Warning);
                if link(ui, "授予权限") {
                    SelectionMonitor::request_accessibility();
                }
            } else if a.diagnostics.selection.is_some() {
                theme::pill(ui, "异常", Danger);
            } else {
                theme::pill(ui, "正常", Neutral);
            }
        });
        if let Some(err) = a.diagnostics.selection.as_deref() {
            let danger = ui.theme().danger;
            ui.text(err).text_sm().text_color(danger).mb(10).w_fill();
        }
        ui.separator();
        let mut auto_start = *a
            .settings_ui
            .auto_start
            .get_or_insert_with(platform::is_auto_start_enabled);
        ui.row().w_fill().py(12).children(|ui| {
            label(ui, "开机自启动", "在系统登录时自动运行 Popper");
            ui.switch(&mut auto_start, "");
        });
        if Some(auto_start) != a.settings_ui.auto_start {
            match platform::set_auto_start_enabled(auto_start) {
                Ok(()) => {
                    a.settings_ui.auto_start = Some(auto_start);
                    a.settings_ui.status.clear();
                }
                Err(err) => a.settings_ui.status = err,
            }
        }
        ui.separator();
        let mut background = a.public_settings.background_enabled;
        ui.row().w_fill().py(12).children(|ui| {
            label(ui, "后台静默运行", "关闭主窗口时保持在后台运行");
            ui.switch(&mut background, "");
        });
        if background != a.public_settings.background_enabled {
            a.apply_settings_update(
                ui,
                SettingsUpdate {
                    background_enabled: Some(background),
                    ..Default::default()
                },
            );
        }
        if a.public_settings.background_enabled {
            ui.separator();
            let mut tray = a.public_settings.tray_enabled;
            ui.row().w_fill().py(12).children(|ui| {
                label(ui, "显示托盘图标", "在系统托盘区域显示 Popper 图标");
                ui.switch(&mut tray, "");
            });
            if tray != a.public_settings.tray_enabled {
                a.apply_settings_update(
                    ui,
                    SettingsUpdate {
                        tray_enabled: Some(tray),
                        ..Default::default()
                    },
                );
            }
        }
    });
}
fn record(s: cpui::Shortcut) -> String {
    let mut out = String::new();
    for (on, label) in [
        (s.mods.ctrl, "Control+"),
        (s.mods.alt, "Alt+"),
        (s.mods.shift, "Shift+"),
        (s.mods.cmd, "Super+"),
    ] {
        if on {
            out.push_str(label);
        }
    }
    out.push_str(&match s.key {
        KeyCode::Char(' ') => "Space".into(),
        KeyCode::Char(c) if c.is_ascii_digit() => format!("Digit{c}"),
        KeyCode::Char('`') => "Backquote".into(),
        KeyCode::Char('\\') => "Backslash".into(),
        KeyCode::Char('[') => "BracketLeft".into(),
        KeyCode::Char(']') => "BracketRight".into(),
        KeyCode::Char(',') => "Comma".into(),
        KeyCode::Char('=') => "Equal".into(),
        KeyCode::Char('-') => "Minus".into(),
        KeyCode::Char('.') => "Period".into(),
        KeyCode::Char('\'') => "Quote".into(),
        KeyCode::Char(';') => "Semicolon".into(),
        KeyCode::Char('/') => "Slash".into(),
        KeyCode::Char(c) => format!("Key{}", c.to_ascii_uppercase()),
        KeyCode::Named(k) => {
            let name = format!("{k:?}");
            match name.as_str() {
                "Left" | "Right" | "Up" | "Down" => format!("Arrow{name}"),
                _ => name,
            }
        }
    });
    out
}

fn format_shortcut(value: &str) -> String {
    value
        .split('+')
        .map(|part| match part {
            "Control" if cfg!(target_os = "macos") => "⌃",
            "Alt" if cfg!(target_os = "macos") => "⌥",
            "Shift" if cfg!(target_os = "macos") => "⇧",
            "Super" if cfg!(target_os = "macos") => "⌘",
            "Control" => "Ctrl",
            "Super" => "Win",
            _ => part
                .strip_prefix("Key")
                .or_else(|| part.strip_prefix("Digit"))
                .unwrap_or(part),
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

#[cfg(windows)]
fn key_down(key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(key.0.into()) < 0 }
}

#[cfg(windows)]
fn windows_key_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    key_down(VK_LWIN) || key_down(VK_RWIN)
}

#[cfg(windows)]
fn snapshot_edge(ui: &mut Ui<'_>, target: ShortcutTarget) -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    ui.request_repaint_after(std::time::Duration::from_millis(8));
    let down = key_down(VK_SNAPSHOT);
    let id = ("snapshot-down", target);
    let previous = ui.local(id, || false);
    ui.local_mut(id, || false, |v| *v = down);
    if !down || previous {
        return None;
    }
    let mut value = String::new();
    for (held, name) in [
        (key_down(VK_CONTROL), "Control+"),
        (key_down(VK_MENU), "Alt+"),
        (key_down(VK_SHIFT), "Shift+"),
        (windows_key_down(), "Super+"),
    ] {
        if held {
            value.push_str(name);
        }
    }
    value.push_str("PrintScreen");
    Some(value)
}

fn shortcut_field(
    ui: &mut Ui<'_>,
    label: &str,
    target: ShortcutTarget,
    recording: &mut Option<ShortcutTarget>,
    value: &mut String,
    status: &mut String,
    error: Option<&str>,
) -> bool {
    use cpui::{Key, Rect};
    if *recording != Some(target) {
        let t = ui.theme();
        let key = ("shortcut-hover", target);
        let was_hovered = ui.local(key, || false);
        let bg = if error.is_some() {
            t.surface
                .mix(t.danger, if t.is_dark() { 0.14 } else { 0.07 })
        } else {
            t.surface
        };
        let border = if error.is_some() {
            t.danger
        } else if was_hovered {
            t.border_strong
        } else {
            t.border
        };
        let (_, response) = outlined_box(ui, label, t.radius, border, |ui| {
            ui.row()
                .w_fill()
                .h(t.control_height)
                .px(12)
                .gap(8)
                .items_center()
                .bg(bg)
                .rounded(t.radius)
                .children_with_response(|ui| {
                    if value.is_empty() {
                        ui.text("未设置").muted().w_fill().truncate();
                    } else {
                        ui.text(format_shortcut(value)).w_fill().truncate();
                    }
                    ui.icon(IconName::Edit)
                        .size(14)
                        .text_color(if error.is_some() {
                            t.danger
                        } else {
                            t.muted_foreground
                        });
                })
        });
        if let Some(err) = error {
            ui.text(err).text_sm().text_color(t.danger).w_fill();
        }
        if response.hovered() != was_hovered {
            ui.local_mut(key, || false, |v| *v = response.hovered());
            ui.request_repaint();
        }
        if response.clicked() {
            *recording = Some(target);
            #[cfg(windows)]
            ui.local_mut(
                ("snapshot-down", target),
                || false,
                |v| *v = key_down(windows::Win32::UI::Input::KeyboardAndMouse::VK_SNAPSHOT),
            );
            ui.request_repaint();
            status.clear();
        }

        return false;
    }
    let t = ui.theme();
    let rec_bg = t
        .surface
        .mix(t.accent, if t.is_dark() { 0.14 } else { 0.08 });
    outlined_box(ui, label, t.radius, t.accent, |ui| {
        let mut closed_by_btn = false;
        let (_, box_resp) = ui
            .row()
            .w_fill()
            .h(t.control_height)
            .px(12)
            .gap(8)
            .items_center()
            .bg(rec_bg)
            .rounded(t.radius)
            .children_with_response(|ui| {
                ui.canvas(10, 10).paint(|p| {
                    p.rounded(Rect::new(2., 2., 6., 6.), 3., t.danger);
                });
                ui.text("请按下快捷键组合… (Esc 取消，Backspace 清除)")
                    .text_sm()
                    .w_fill()
                    .truncate();
                let hover = theme::palette(ui).hover_bg;
                let (_, close) = ui
                    .row()
                    .size(24, 24)
                    .center()
                    .rounded(4)
                    .hover(|s| s.bg(hover))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Close)
                            .size(14)
                            .text_color(t.muted_foreground);
                    });
                ui.tooltip(&close, "取消录制");
                closed_by_btn = close.clicked();
            });
        let rect = box_resp.rect();
        if closed_by_btn
            || (ui.input().pressed
                && rect.w > 0.
                && ui.pointer().is_some_and(|(x, y)| !rect.contains(x, y)))
        {
            *recording = None;
            status.clear();
        }
    });
    if *recording != Some(target) {
        return false;
    }
    let key = ui.input().shortcuts.first().copied();
    #[cfg(windows)]
    let key = key.map(|mut key| {
        key.mods.cmd |= windows_key_down();
        key
    });
    #[cfg(windows)]
    let snapshot = snapshot_edge(ui, target);
    #[cfg(not(windows))]
    let snapshot = None;
    let cancel_rec = match key {
        Some(s) => s.key == KeyCode::Named(Key::Escape) && s.mods == Default::default(),
        None => ui.take_key(Key::Escape),
    };
    if cancel_rec {
        *recording = None;
        status.clear();
        return false;
    }
    let clear = match key {
        Some(s) => {
            matches!(s.key, KeyCode::Named(Key::Backspace | Key::Delete))
                && s.mods == Default::default()
        }
        None => ui.take_key(Key::Backspace) || ui.take_key(Key::Delete),
    };
    let next = if clear {
        String::new()
    } else if let Some(next) = snapshot.or_else(|| key.map(record)) {
        if !popper_core::quick_ask::valid_shortcut(&next) {
            *status = "请使用修饰键与按键组合，或按 F1–F12".into();
            return false;
        }
        next
    } else {
        return false;
    };
    *recording = None;
    status.clear();
    if *value == next {
        return false;
    }
    *value = next;
    true
}

fn shortcut(ui: &mut Ui<'_>, a: &mut PopperApp) {
    let mut value = a.public_settings.quick_ask_shortcut.clone();
    let st = &mut a.settings_ui;
    if shortcut_field(
        ui,
        "快捷键",
        ShortcutTarget::QuickAsk,
        &mut st.recording_shortcut,
        &mut value,
        &mut st.status,
        a.diagnostics.shortcut.as_deref(),
    ) {
        a.apply_settings_update(
            ui,
            SettingsUpdate {
                quick_ask_shortcut: Some(value),
                ..Default::default()
            },
        );
    }
}
fn result(ui: &mut Ui<'_>, a: &mut PopperApp) {
    let mut r = a.public_settings.result.clone();
    setting(
        ui,
        "默认置顶",
        "新动作浮窗保持在其他窗口上方",
        |ui| {
            ui.switch(&mut r.default_pinned, "");
        },
    );
    ui.separator();
    setting(
        ui,
        "窗口关闭方式",
        "选择何时隐藏动作浮窗",
        |ui| {
            use ResultDismissMode::*;
            ui.select(
                &mut r.dismiss_mode,
                &[
                    (Manual, "手动关闭"),
                    (Blur, "失焦隐藏"),
                    (PointerLeave, "鼠标移出隐藏"),
                ],
            );
        },
    );
    ui.separator();
    setting(
        ui,
        "窗口尺寸记忆",
        "清除上次保存的窗口尺寸",
        |ui| {
            if ui.button("重置默认尺寸").clicked() {
                if a.accept_settings(ui, a.settings.clear_result_last_size()) {
                    a.settings_ui.info_notice = Some("已恢复默认窗口尺寸".into());
                }
            }
        },
    );
    if r != a.public_settings.result {
        a.apply_settings_update(
            ui,
            SettingsUpdate {
                result: Some(r),
                ..Default::default()
            },
        );
    }
}
fn capsule_button(ui: &mut Ui<'_>, label: &str, primary: bool) -> bool {
    let button = ui.button(label);
    if primary {
        button.primary()
    } else {
        button.outline()
    }
    .clicked()
}
fn capture_hex(value: &str) -> Option<&str> {
    let hex = value.strip_prefix('#').unwrap_or(value);
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

fn screen(ui: &mut Ui<'_>, a: &mut PopperApp) {
    use cpui::Color;
    let st = &mut a.settings_ui;
    let mut next = a.public_settings.capture.clone();
    let defaults = CaptureSettings::default();
    let mut shortcut_changed = false;
    card(ui, |ui| {
        for (target, title, detail, input, saved, diagnostic) in [
            (
                ShortcutTarget::Capture,
                "截图",
                "启动屏幕区域截图",
                &mut next.shortcut,
                &a.public_settings.capture.shortcut,
                &a.diagnostics.capture_shortcut,
            ),
            (
                ShortcutTarget::Paste,
                "贴图",
                "将剪贴板首张图片贴在屏幕上",
                &mut next.paste_shortcut,
                &a.public_settings.capture.paste_shortcut,
                &a.diagnostics.paste_shortcut,
            ),
        ] {
            setting(ui, title, detail, |ui| {
                ui.row().w(284).children(|ui| {
                    let error = if input == saved {
                        diagnostic.as_deref()
                    } else {
                        None
                    };
                    shortcut_changed |= shortcut_field(
                        ui,
                        "快捷键",
                        target,
                        &mut st.recording_shortcut,
                        input,
                        &mut st.status,
                        error,
                    );
                });
            });
            ui.separator();
        }
        setting(
            ui,
            "标注颜色",
            "画笔、文本和框选的初始标注颜色",
            |ui| {
                const COLORS: [&str; 6] = [
                    "#FF3B30", "#FF9500", "#FFCC00", "#34C759", "#007AFF", "#AF52DE",
                ];
                let mut draft = st
                    .capture_color
                    .clone()
                    .unwrap_or_else(|| next.color.clone());
                let invalid = st.capture_color.is_some() && capture_hex(&draft).is_none();
                ui.column().items_end().gap(4).children(|ui| {
                    ui.row().items_center().gap(6).children(|ui| {
                        if ui
                            .button("还原")
                            .icon(IconName::Undo)
                            .icon_only()
                            .ghost()
                            .tooltip("还原默认颜色")
                            .disabled(next.color.eq_ignore_ascii_case(&defaults.color))
                            .clicked()
                        {
                            next.color.clone_from(&defaults.color);
                            st.capture_color = None;
                        }
                        let accent = ui.theme().accent;
                        for hex in COLORS {
                            let active = next.color.eq_ignore_ascii_case(hex);
                            let swatch = u32::from_str_radix(&hex[1..], 16)
                                .map(Color::hex)
                                .unwrap_or(accent);
                            let (_, resp) = ui
                                .row()
                                .size(22, 22)
                                .center()
                                .rounded_full()
                                .when(active, |r| r.border(2., accent))
                                .children_with_response(|ui| {
                                    ui.row()
                                        .size(16, 16)
                                        .rounded_full()
                                        .bg(swatch)
                                        .children(|_| {});
                                });
                            ui.tooltip(&resp, hex);
                            if resp.clicked() {
                                next.color = hex.into();
                                st.capture_color = None;
                            }
                        }
                        let edited = theme::framed_input(ui, "highlight-color", Some(96.), |ui| {
                            ui.text_input(&mut draft).unframed().w_fill().response()
                        })
                        .changed();
                        if edited {
                            if let Some(hex) = capture_hex(&draft) {
                                let color = format!("#{hex}");
                                if !color.eq_ignore_ascii_case(&next.color) {
                                    next.color = color;
                                }
                            }
                            st.capture_color = Some(draft);
                        }
                    });
                    if invalid {
                        let danger = ui.theme().danger;
                        ui.text("请输入 6 位十六进制色值（如 #FF3B30）")
                            .text_sm()
                            .text_color(danger);
                    }
                });
            },
        );
        ui.separator();
        setting(
            ui,
            "默认线宽",
            "画笔与形状标注的默认线条宽度",
            |ui| {
                ui.row().items_center().gap(10).children(|ui| {
                    let width = &mut next.line_width;
                    if ui
                        .button("还原")
                        .icon(IconName::Undo)
                        .icon_only()
                        .ghost()
                        .tooltip("还原默认线宽")
                        .disabled(*width == defaults.line_width)
                        .clicked()
                    {
                        *width = defaults.line_width;
                    }
                    ui.text(format!("{width} px")).tabular_nums(true);
                    ui.row()
                        .bg_surface()
                        .bordered()
                        .rounded(8)
                        .gap(0)
                        .items_center()
                        .children(|ui| {
                            if ui
                                .button("减小线宽")
                                .icon(IconName::Minus)
                                .icon_only()
                                .tooltip("减小线宽")
                                .ghost()
                                .w(44)
                                .disabled(*width <= 1)
                                .clicked()
                            {
                                *width = width.saturating_sub(1).max(1);
                            }
                            ui.vertical_separator();
                            if ui
                                .button("增大线宽")
                                .icon(IconName::Plus)
                                .icon_only()
                                .tooltip("增大线宽")
                                .ghost()
                                .w(44)
                                .disabled(*width >= 12)
                                .clicked()
                            {
                                *width = width.saturating_add(1).min(12);
                            }
                        });
                });
            },
        );
    });
    if shortcut_changed || next != a.public_settings.capture {
        a.apply_settings_update(
            ui,
            SettingsUpdate {
                capture: Some(next),
                ..Default::default()
            },
        );
    }
}
fn translate(ui: &mut Ui<'_>, a: &mut PopperApp) {
    use TranslationLanguage::*;
    let langs = [
        (ZhCn, "中文"),
        (EnUs, "英语"),
        (JaJp, "日语"),
        (KoKr, "韩语"),
        (RuRu, "俄语"),
        (DeDe, "德语"),
        (FrFr, "法语"),
    ];
    let mut t = a.public_settings.translate.clone();

    heading(
        ui,
        "回复与翻译",
        "设置 AI 回复与翻译的语言偏好及英文词典查词方式",
    );
    card(ui, |ui| {
        let mut locale = a.public_settings.locale;
        setting(
            ui,
            "AI 默认回复语言",
            "AI 生成回复时优先使用的语言",
            |ui| {
                ui.select(
                    &mut locale,
                    &[(Locale::ZhCn, "简体中文"), (Locale::EnUs, "English")],
                )
                .w(230);
            },
        );
        ui.separator();
        setting(
            ui,
            "翻译主语言",
            "全文翻译与选词翻译的目标语言",
            |ui| {
                ui.select(&mut t.primary_language, &langs).w(230);
            },
        );
        ui.separator();
        setting(
            ui,
            "备选语言",
            "主语言不适用时使用的后备翻译语言",
            |ui| {
                ui.select(&mut t.alternate_language, &langs).w(230);
            },
        );
        ui.separator();
        setting(
            ui,
            "启用英文词典查词",
            "选词时自动查询英文词典释义",
            |ui| {
                ui.switch(&mut t.dictionary_enabled, "");
            },
        );
        if locale != a.public_settings.locale || t != a.public_settings.translate {
            a.apply_settings_update(
                ui,
                SettingsUpdate {
                    locale: Some(locale),
                    translate: Some(t),
                    ..Default::default()
                },
            );
        }
    });
    heading(ui, "欧路生词本", "授权后可将查询的单词同步到欧路生词本");
    card(ui, |ui| {
        ui.column().w_fill().p(18).gap(10).children(|ui| {
            let st = &mut a.settings_ui;
            if st.eudic.is_none() {
                match a.settings.eudic_authorization() {
                    Ok(v) => st.eudic = Some(v.is_some()),
                    Err(e) => {
                        ui.text(e.to_string());
                        return;
                    }
                }
            }

            ui.row().w_fill().children(|ui| {
                ui.text("同步状态").font_semibold();
                ui.spacer();
                if st.eudic == Some(true) {
                    theme::pill(ui, "已授权", Success);
                } else {
                    theme::pill(ui, "未授权", Warning);
                }
            });
            let confirm_clear = ui.local("eudic-confirm-clear", || false);
            let is_authorized = st.eudic == Some(true);
            let (clear_click, save) = ui.row().w_fill().gap(8).children(|ui| {
                theme::framed_input(ui, "eudic-token", None, |ui| {
                    ui.text_input(&mut st.token)
                        .password()
                        .placeholder("输入授权令牌（Token）")
                        .unframed()
                        .w_fill()
                        .response()
                });
                let clear_click = is_authorized
                    && capsule_button(
                        ui,
                        if confirm_clear {
                            "确认清除"
                        } else {
                            "清除授权"
                        },
                        false,
                    );
                let save = ui
                    .button("保存授权")
                    .primary()
                    .disabled(st.token.trim().is_empty())
                    .clicked();
                (clear_click, save)
            });
            let mut clear = false;
            if clear_click {
                if confirm_clear {
                    clear = true;
                    ui.local_mut("eudic-confirm-clear", || false, |c| *c = false);
                } else {
                    ui.local_mut("eudic-confirm-clear", || false, |c| *c = true);
                }
            } else if save && confirm_clear {
                ui.local_mut("eudic-confirm-clear", || false, |c| *c = false);
            }
            if save || clear {
                let value = if clear { "" } else { st.token.trim() };
                match a.settings.set_eudic_authorization(value) {
                    Ok(()) => {
                        st.token.clear();
                        st.eudic = None;
                        a.accept_settings(ui, a.settings.get_public_settings());
                    }
                    Err(e) => st.status = e,
                }
            }
        });
    });
}
fn app_stem(id: &str) -> &str {
    id.rsplit_once('.')
        .filter(|(stem, ext)| {
            !stem.is_empty() && (ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("app"))
        })
        .map_or(id, |(stem, _)| stem)
}

fn filter_row(ui: &mut Ui<'_>, item: &mut FilteredApplication) -> (bool, bool) {
    let t = ui.theme();
    let p = theme::palette(ui);
    let stem = app_stem(&item.id);
    let subtitle = if !item.name.is_empty() {
        &item.name
    } else if stem != item.id {
        stem
    } else {
        "应用程序"
    };
    ui.column().gap(0).w_fill().children(|ui| {
        ui.separator();
        ui.row()
            .w_fill()
            .gap(10)
            .px(14)
            .py(11)
            .items_center()
            .hover(|s| s.bg(p.hover_bg))
            .children(|ui| {
                ui.icon(IconName::GripVertical)
                    .text_color(t.muted_foreground);
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text(&item.id).font_semibold().w_fill().truncate();
                    ui.text(subtitle).muted().text_sm().w_fill().truncate();
                });
                let changed = ui.switch(&mut item.enabled, "").changed();
                let delete = ui
                    .button("移出应用")
                    .tooltip("移出应用")
                    .icon(IconName::Close)
                    .icon_only()
                    .small()
                    .ghost()
                    .clicked();
                (changed, delete)
            })
    })
}

fn filter_dialog(
    ui: &mut Ui<'_>,
    state: &mut SettingsUiState,
    entries: &mut Vec<FilteredApplication>,
) -> bool {
    let mut added = false;
    ui.dialog("add-filter-app")
        .title("添加过滤应用")
        .children(|ui| {
            if let Some(paths) = ui.file_dialog_result("filter-app-picker")
                && let Some(file) = paths.first().and_then(|p| p.file_name())
            {
                state.filter_app_id = file.to_string_lossy().into_owned();
                if state.filter_app_name.trim().is_empty() {
                    state.filter_app_name = app_stem(&state.filter_app_id).into();
                }
            }
            ui.column().w_fill().gap(14).children(|ui| {
                ui.row().w_fill().gap(8).items_end().children(|ui| {
                    outlined_input(
                        ui,
                        "filter-app-id",
                        "进程名或应用标识",
                        &mut state.filter_app_id,
                        "例如：Photoshop.exe",
                        false,
                    );
                    if ui.button("浏览…").outline().clicked() {
                        ui.show_file_dialog(
                            "filter-app-picker",
                            cpui::FileDialog::open_files().title("选择应用程序"),
                        );
                    }
                });
                outlined_input(
                    ui,
                    "filter-app-name",
                    "显示名称（可选）",
                    &mut state.filter_app_name,
                    "例如：Adobe Photoshop",
                    false,
                );
                if !state.dialog_error.is_empty() {
                    let t = ui.theme();
                    ui.text(&state.dialog_error).text_sm().text_color(t.danger);
                }
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").ghost().clicked() {
                        ui.close_dialog("add-filter-app");
                        state.dialog_error.clear();
                    }
                    if capsule_button(ui, "添加应用", true) {
                        let id = state.filter_app_id.trim();
                        let key = id.to_lowercase();
                        if id.is_empty() {
                            state.dialog_error = "请输入进程名或应用标识".into();
                        } else if entries.iter().any(|v| v.id.to_lowercase() == key) {
                            state.dialog_error = "该应用已在列表中".into();
                        } else {
                            entries.push(FilteredApplication {
                                id: id.into(),
                                name: state.filter_app_name.trim().into(),
                                enabled: true,
                            });
                            state.dialog_error.clear();
                            added = true;
                        }
                    }
                });
            });
        });
    if ui.dialog_dismissed("add-filter-app") {
        state.dialog_error.clear();
    }
    added
}

fn filter(ui: &mut Ui<'_>, a: &mut PopperApp) {
    let t = ui.theme();
    let p = theme::palette(ui);
    let mut f = a.public_settings.filter.clone();
    if f.entries.is_empty() {
        f.entries = f
            .applications
            .iter()
            .map(|id| FilteredApplication {
                id: id.clone(),
                name: String::new(),
                enabled: true,
            })
            .collect();
    }
    let mut changed = false;
    ui.column().w_fill().gap(10).children(|ui| {
        card(ui, |ui| {
            ui.row().w_fill().px(16).py(10).children(|ui| {
                ui.text("过滤模式").font_semibold();
            });
            ui.separator();
            ui.column().w_fill().p(14).children(|ui| {
                ui.row()
                    .w_fill()
                    .bg_surface()
                    .bordered()
                    .rounded(10)
                    .gap(0)
                    .children(|ui| {
                        let active_bg = p.accent_soft;
                        for (mode, label) in [
                            (FilterMode::Blacklist, "黑名单模式：在以下应用中禁用"),
                            (FilterMode::Whitelist, "白名单模式：仅在以下应用中启用"),
                        ] {
                            if mode == FilterMode::Whitelist {
                                ui.vertical_separator();
                            }
                            let selected = (mode == FilterMode::Whitelist)
                                == (f.mode == FilterMode::Whitelist);
                            let tab = ui.row().w_fill().justify_center().py(9).rounded(9);
                            let tab = if selected {
                                tab.bg(active_bg)
                            } else {
                                tab.hover(|s| s.bg(p.hover_bg))
                            };
                            let (_, response) = tab.children_with_response(|ui| {
                                if selected {
                                    ui.text(label).text_sm().font_medium().text_color(t.accent);
                                } else {
                                    ui.text(label).text_sm().text_color(t.muted_foreground);
                                }
                            });
                            if response.clicked() && f.mode != mode {
                                f.mode = mode;
                                changed = true;
                            }
                        }
                    });
            });
        });
        card(ui, |ui| {
            ui.row()
                .w_fill()
                .px(16)
                .py(10)
                .gap(8)
                .items_center()
                .children(|ui| {
                    theme::framed_input(ui, "filter-search", Some(220.), |ui| {
                        ui.text_input(&mut a.settings_ui.filter_search)
                            .unframed()
                            .placeholder("搜索已过滤应用…")
                            .w_fill()
                            .response()
                    });
                    ui.spacer();
                    if ui.button("添加应用").outline().clicked() {
                        a.settings_ui.filter_app_id.clear();
                        a.settings_ui.filter_app_name.clear();
                        a.settings_ui.dialog_error.clear();
                        ui.open_dialog("add-filter-app");
                    }
                });
            if let Some((index, item)) = a.settings_ui.undo_filter.clone() {
                let mut undo = false;
                let mut dismiss = false;
                ui.separator();
                ui.row()
                    .w_fill()
                    .px(16)
                    .py(8)
                    .gap(8)
                    .items_center()
                    .bg(p.inset_bg)
                    .children(|ui| {
                        ui.text(format!("已移出 {}", item.id)).text_sm().w_fill();
                        undo = ui.button("撤销").small().outline().clicked();
                        dismiss = ui
                            .button("关闭")
                            .icon(IconName::Close)
                            .icon_only()
                            .small()
                            .ghost()
                            .tooltip("关闭")
                            .clicked();
                    });
                if undo {
                    let pos = index.min(f.entries.len());
                    f.entries.insert(pos, item);
                    a.settings_ui.undo_filter = None;
                    changed = true;
                } else if dismiss {
                    a.settings_ui.undo_filter = None;
                }
            }
            let query = a.settings_ui.filter_search.trim().to_lowercase();
            let slots: Vec<_> = f
                .entries
                .iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    (v.id.to_lowercase().contains(&query) || v.name.to_lowercase().contains(&query))
                        .then_some(i)
                })
                .collect();
            if slots.is_empty() {
                ui.separator();
                ui.column()
                    .w_fill()
                    .items_center()
                    .gap(4)
                    .py(24)
                    .children(|ui| {
                        ui.text(if query.is_empty() {
                            "尚未添加应用"
                        } else {
                            "未找到匹配的应用"
                        })
                        .muted();
                        if query.is_empty() && f.mode == FilterMode::Whitelist {
                            ui.text("白名单为空时，划词功能将在所有应用中停用")
                                .text_sm()
                                .text_color(t.warning);
                        }
                    });
                return;
            }
            let mut visible: Vec<_> = slots.iter().map(|&i| f.entries[i].clone()).collect();
            let mut remove = None;
            let moved = ui.key(&query, |ui| {
                ui.reorderable(&mut visible, |v| v.id.to_lowercase())
                    .w_fill()
                    .gap(0)
                    .show(|ui, item, _| {
                        let (toggle, delete) = filter_row(ui, item);
                        changed |= toggle;
                        if delete {
                            remove = Some(item.id.clone());
                        }
                    })
            });
            changed |= moved.is_some();
            for (slot, item) in slots.into_iter().zip(visible) {
                f.entries[slot] = item;
            }
            if let Some(id) = remove
                && let Some(pos) = f.entries.iter().position(|v| v.id == id)
            {
                let removed = f.entries.remove(pos);
                a.settings_ui.undo_filter = Some((pos, removed));
                changed = true;
            }
        });
    });
    let added = filter_dialog(ui, &mut a.settings_ui, &mut f.entries);
    if changed || added {
        if f.entries.is_empty() {
            f.applications.clear();
        }
        if f.mode == FilterMode::Default {
            f.mode = FilterMode::Blacklist;
        }
        if a.apply_settings_update(
            ui,
            SettingsUpdate {
                filter: Some(f),
                ..Default::default()
            },
        ) && added
        {
            a.settings_ui.filter_app_id.clear();
            a.settings_ui.filter_app_name.clear();
            ui.close_dialog("add-filter-app");
        }
    }
}
#[derive(Default)]
pub(crate) struct ProviderForm {
    api_key: String,
    original_api_key: Option<String>,
    model_input: String,
    pub(crate) models: Vec<(ProviderModel, bool)>,
    pub(crate) testing: Option<Instant>,
    pub(crate) syncing: Option<Instant>,
    pub(crate) probe_status: Option<(bool, String)>,
    kind: ProviderKind,
    name: String,
    url: String,
    workspace: String,
    id: Option<String>,
}
fn providers(ui: &mut Ui<'_>, a: &mut PopperApp) {
    ui.column().w_fill().gap(10).children(|ui| {
        ui.row().w_fill().gap(12).children(|ui| {
            heading(ui, "AI 服务商", "连接和管理可用的 AI 推理模型与 API 接入点");
            if ui.button("添加 AI 服务商").icon(IconName::Plus).clicked() {
                a.settings_ui.provider = ProviderForm::default();
                a.settings_ui.dialog_error.clear();
                ui.open_dialog("add-provider");
            }
        });
        if a.public_settings.providers.is_empty() {
            card(ui, |ui| {
                ui.column()
                    .w_fill()
                    .items_center()
                    .py(28)
                    .px(16)
                    .gap(6)
                    .children(|ui| {
                        ui.text("尚未配置 AI 服务商").font_medium();
                        ui.text("添加 OpenAI 兼容或 DSH 网关后即可使用划词与提问功能")
                            .text_sm()
                            .muted();
                    });
            });
        }
        for p in a.public_settings.providers.clone() {
            ui.key(&p.id, |ui| provider_card(ui, a, &p));
        }
    });
    let mut f = std::mem::take(&mut a.settings_ui.provider);
    let title = if f.id.is_some() {
        "编辑 AI 服务商"
    } else {
        "添加 AI 服务商"
    };
    ui.dialog("add-provider").title(title).children(|ui| {
        ui.column()
            .w_fill()
            .gap(14)
            .children(|ui| add_provider(ui, a, &mut f));
    });
    if ui.dialog_dismissed("add-provider") || !ui.is_dialog_open("add-provider") {
        f = ProviderForm::default();
        a.settings_ui.dialog_error.clear();
    }
    a.settings_ui.provider = f;
    if let Some(id) = a.settings_ui.confirm.clone() {
        let name = a
            .public_settings
            .providers
            .iter()
            .find(|p| p.id == id)
            .map(|p| &p.name)
            .unwrap_or(&id);
        if ui
            .alert_dialog("delete-provider", format!("删除服务商「{name}」？"))
            .description("将同时移除本地保存的 API Key 与模型配置，此操作不可撤销。")
            .confirm("删除")
            .danger()
            .confirmed()
        {
            a.accept_settings(ui, a.settings.delete_provider(&id));
            a.settings_ui.confirm = None;
        } else if ui.dialog_dismissed("delete-provider") || !ui.is_dialog_open("delete-provider") {
            a.settings_ui.confirm = None;
        }
    }
}

fn provider_card(ui: &mut Ui<'_>, a: &mut PopperApp, p: &PublicProviderConfig) {
    let id = &p.id;
    let strong = ui.theme().border_strong;
    ui.row()
        .w_fill()
        .px(16)
        .py(12)
        .gap(10)
        .bg_surface()
        .bordered()
        .rounded(12)
        .hover(|s| s.border(1., strong))
        .children(|ui| {
            let dsh = p.kind == ProviderKind::Dsh;
            let muted = ui.theme().muted_foreground;
            ui.icon(if dsh {
                IconName::Server
            } else {
                IconName::Globe
            })
            .size(18)
            .text_color(muted);
            ui.column().w_fill().gap(3).children(|ui| {
                ui.text(&p.name).font_semibold().w_fill().truncate();
                ui.text(if dsh {
                    format!("DSH · {} 个模型", p.models.len())
                } else {
                    format!("OpenAI 兼容 · {}", p.base_url)
                })
                .muted()
                .text_sm()
                .w_fill()
                .truncate();
            });
            let local = dsh
                && url::Url::parse(&p.base_url)
                    .ok()
                    .is_some_and(|url| match url.host() {
                        Some(url::Host::Domain("localhost")) => true,
                        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                        _ => false,
                    });
            if !p.enabled {
                ui.text("未启用").text_sm().muted();
            } else if p.key_configured || local {
                ui.text("已配置").text_sm().muted();
            } else {
                theme::pill(ui, "未配置", Warning);
            }
            let mut enabled = p.enabled;
            if ui.switch(&mut enabled, "").changed() {
                let mut list = a.settings.get_settings().providers;
                if let Some(v) = list.iter_mut().find(|v| v.id == *id) {
                    v.enabled = enabled;
                }
                a.apply_settings_update(
                    ui,
                    SettingsUpdate {
                        providers: Some(list),
                        ..Default::default()
                    },
                );
            }

            let edit = ui
                .button("配置服务商")
                .icon(IconName::Settings)
                .icon_only()
                .tooltip("配置服务商")
                .small()
                .ghost()
                .clicked();
            let delete = danger_link(ui, "", IconName::Trash);
            if edit {
                let (api_key, original_api_key, probe_status) = match a.settings.get_api_key(id) {
                    Ok(k) => {
                        let key = k.unwrap_or_default();
                        (key.clone(), Some(key), None)
                    }
                    Err(e) => (String::new(), None, Some((false, e.to_string()))),
                };
                a.settings_ui.provider = ProviderForm {
                    id: Some(id.clone()),
                    kind: p.kind,
                    name: p.name.clone(),
                    url: p.base_url.clone(),
                    workspace: p.dsh_workspace.clone().unwrap_or_default(),
                    models: p.models.iter().cloned().map(|m| (m, true)).collect(),
                    api_key,
                    original_api_key,
                    probe_status,
                    ..Default::default()
                };

                a.settings_ui.dialog_error.clear();
                ui.open_dialog("add-provider");
            } else if delete {
                a.settings_ui.confirm = Some(id.clone());
                ui.open_dialog("delete-provider");
            }
        });
}

fn short_model_label(label: &str) -> &str {
    label
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .unwrap_or(label)
}

fn model_select(
    ui: &mut Ui<'_>,
    key: &str,
    label: &str,
    model: &mut DefaultAiModel,
    choices: &[(DefaultAiModel, String)],
    short_trigger: bool,
) -> bool {
    let t = ui.theme();
    let p = theme::palette(ui);
    let full_label = choices
        .iter()
        .find(|(choice, _)| choice == model)
        .map(|(_, label)| label.as_str())
        .unwrap_or(if model.model_id.is_empty() {
            "未指定"
        } else {
            &model.model_id
        });
    let trigger_label = if short_trigger {
        short_model_label(full_label)
    } else {
        full_label
    };
    let state_key = ("model-select", key);
    let state = ui.local(state_key, || (false, false));
    let border = field_border(t, state);
    let (_, trigger) = outlined_box(ui, label, t.radius, border, |ui| {
        ui.row()
            .w_fill()
            .h(t.control_height)
            .px(12)
            .gap(8)
            .items_center()
            .bg_surface()
            .rounded(t.radius)
            .children_with_response(|ui| {
                ui.text(trigger_label).w_fill().truncate();
                ui.icon(IconName::ChevronDown)
                    .size(14)
                    .text_color(t.muted_foreground);
            })
    });

    let mut changed = false;
    let min_w = (trigger.rect().w - t.spacing * 4.0 - 2.0).max(0.0);
    let is_open = ui
        .popover(&trigger)
        .children(|ui| {
            let active_bg = p.accent_soft;
            ui.column().min_w(min_w).gap(2).children(|ui| {
                for (choice, label) in choices {
                    let selected = *model == *choice;
                    let row = ui
                        .row()
                        .w_fill()
                        .px(10)
                        .py(7)
                        .gap(12)
                        .rounded(7)
                        .items_center();
                    let row = if selected {
                        row.bg(active_bg)
                    } else {
                        row.hover(|s| s.bg(p.hover_bg))
                    };
                    let (_, response) = row.children_with_response(|ui| {
                        if selected {
                            ui.text(label)
                                .font_medium()
                                .text_color(t.accent)
                                .w_fill()
                                .truncate();
                            ui.icon(IconName::Check).size(14).text_color(t.accent);
                        } else {
                            ui.text(label).w_fill().truncate();
                            ui.row().w(14).h(14).children(|_| {});
                        }
                    });
                    if response.clicked() {
                        if !selected {
                            *model = choice.clone();
                            changed = true;
                        }
                        ui.close_popover();
                    }
                }
            });
        })
        .is_some();
    let next = (is_open, trigger.hovered());
    if next != state {
        ui.local_mut(state_key, || (false, false), |v| *v = next);
        ui.request_repaint();
    }
    changed
}

fn actions(ui: &mut Ui<'_>, a: &mut PopperApp) {
    match a.settings_ui.page {
        ActionPage::Result => return card(ui, |ui| result(ui, a)),
        ActionPage::Filter => return filter(ui, a),
        ActionPage::Actions => {}
    }
    let mut choices = vec![(DefaultAiModel::default(), "未指定".to_string())];
    for p in &a.public_settings.providers {
        for m in &p.models {
            choices.push((
                DefaultAiModel {
                    provider_id: p.id.clone(),
                    model_id: m.id.clone(),
                },
                format!("{} / {}", p.name, m.id),
            ));
        }
    }

    card(ui, |ui| {
        ui.row().w_fill().px(16).py(10).gap(8).children(|ui| {
            ui.text("快捷提问").font_semibold();
            ui.spacer();
            if ui.switch(&mut a.actions_enabled, "").changed() {
                ui.request_repaint();
            }
        });
        if a.actions_enabled {
            ui.separator();
            ui.row()
                .w_fill()
                .px(16)
                .py(14)
                .gap(20)
                .items_start()
                .children(|ui| {
                    let mut model = a.public_settings.default_ai.clone();
                    if model_select(ui, "default", "默认 AI 模型", &mut model, &choices, true) {
                        a.apply_settings_update(
                            ui,
                            SettingsUpdate {
                                default_ai: Some(model),
                                ..Default::default()
                            },
                        );
                    }

                    ui.column().w_fill().gap(6).children(|ui| {
                        shortcut(ui, a);
                    });
                });
        } else {
            ui.separator();
            ui.row().w_fill().px(16).py(12).children(|ui| {
                ui.text("启用后可配置快捷提问与划词动作")
                    .text_sm()
                    .muted();
            });
        }
    });
    if a.actions_enabled {
        action_list(ui, a, choices);
    }
}
fn action_list(ui: &mut Ui<'_>, a: &mut PopperApp, mut choices: Vec<(DefaultAiModel, String)>) {
    let mut list = a.public_settings.actions.clone();
    let p = theme::palette(ui);
    let t = ui.theme();
    ui.column().w_fill().gap(8).children(|ui| {
        ui.text("划词悬浮动作条").font_semibold();
        ui.stack()
            .w_fill()
            .bg(p.inset_bg)
            .rounded(12)
            .justify_center()
            .items_center()
            .children(|ui| {
                ui.canvas(cpui::Sizing::FILL, 96)
                    .pointer_events_none()
                    .paint(|canvas| {
                        let (w, h) = canvas.size();
                        let dot = t.foreground.alpha(0.11);
                        for x in (8..w as usize).step_by(16) {
                            for y in (8..h as usize).step_by(16) {
                                canvas.rounded(
                                    cpui::Rect::new(x as f32 - 1., y as f32 - 1., 2., 2.),
                                    1.,
                                    dot,
                                );
                            }
                        }
                    });
                let mut actions = list
                    .iter()
                    .filter(|v| v.enabled && v.kind != ActionKind::Ask)
                    .take(MAX_ENABLED_ACTIONS)
                    .peekable();
                let has_actions = actions.peek().is_some();
                ui.row()
                    .items_center()
                    .gap(4)
                    .px(8)
                    .py(6)
                    .bg_surface()
                    .bordered()
                    .rounded_full()
                    .shadow_md()
                    .children(|ui| {
                        ui.row()
                            .items_center()
                            .gap(6)
                            .px(8)
                            .py(4)
                            .rounded_full()
                            .children(|ui| {
                                theme::popper_icon(ui, 18.);
                                ui.text("问 AI").font_medium();
                            });
                        if has_actions {
                            ui.column().w(1).h(18).bg(t.border).children(|_| {});
                        }
                        for item in actions {
                            ui.row()
                                .items_center()
                                .gap(4)
                                .px(8)
                                .py(4)
                                .rounded_full()
                                .children(|ui| {
                                    ui.icon(super::icons::action(&item.icon))
                                        .text_color(t.muted_foreground);
                                    ui.text(&item.name).text_sm().truncate();
                                });
                        }
                    });
            });
    });
    let mut changed = false;
    let mut committed = false;
    ui.column().w_fill().gap(8).children(|ui| {
        ui.text("动作列表").font_semibold();
        card(ui, |ui| {
            let add = ui.row().w_fill().px(16).py(10).gap(8).children(|ui| {
                theme::framed_input(ui, "action-search", Some(200.), |ui| {
                    ui.text_input(&mut a.settings_ui.action_search)
                        .placeholder("搜索动作")
                        .unframed()
                        .w_fill()
                        .response()
                });
                ui.spacer();
                ui.button("新增动作").outline().clicked()
            });
            // Keep hidden actions in their original slots during filtered reordering.
            let query = a.settings_ui.action_search.trim().to_lowercase();
            let slots: Vec<_> = list
                .iter()
                .enumerate()
                .filter_map(|(i, item)| item.name.to_lowercase().contains(&query).then_some(i))
                .collect();
            let mut visible: Vec<_> = slots.iter().map(|&i| list[i].clone()).collect();
            let mut remove = None;
            let moved = if slots.is_empty() {
                ui.separator();
                ui.row().w_fill().justify_center().py(20).children(|ui| {
                    ui.text("未找到匹配的动作").muted();
                });
                None
            } else {
                ui.key(&query, |ui| {
                    ui.reorderable(&mut visible, |v| v.id.clone())
                        .w_fill()
                        .gap(0)
                        .show(|ui, item, _| {
                            ui.column().gap(0).w_fill().children(|ui| {
                                ui.separator();
                                ui.row()
                                    .w_fill()
                                    .gap(8)
                                    .px(14)
                                    .py(11)
                                    .hover(|s| s.bg(p.hover_bg))
                                    .children(|ui| {
                                        let muted = ui.theme().muted_foreground;
                                        ui.icon(IconName::GripVertical).text_color(muted);
                                        ui.icon(super::icons::action(&item.icon))
                                            .size(16)
                                            .text_color(muted);
                                        ui.column().w_fill().gap(3).children(|ui| {
                                            ui.text(&item.name).font_semibold().w_fill().truncate();
                                            ui.text(
                                                item.model_id
                                                    .as_deref()
                                                    .filter(|id| !id.is_empty())
                                                    .unwrap_or("默认模型"),
                                            )
                                            .muted()
                                            .text_sm()
                                            .w_fill()
                                            .truncate();
                                        });
                                        if ui
                                            .button("编辑")
                                            .tooltip("编辑")
                                            .icon(IconName::Edit)
                                            .icon_only()
                                            .small()
                                            .ghost()
                                            .clicked()
                                        {
                                            a.settings_ui.action = Some(item.clone());
                                            a.settings_ui.dialog_error.clear();
                                            ui.open_dialog("action-editor");
                                        }
                                        if item.kind == ActionKind::Custom {
                                            let arm_key =
                                                ("confirm-delete-action", item.id.clone());
                                            let armed = ui.local(&arm_key, || false);
                                            if ui
                                                .button(if armed { "确认删除" } else { "删除" })
                                                .tooltip(if armed {
                                                    "再次点击永久删除此自定义动作"
                                                } else {
                                                    "删除自定义动作"
                                                })
                                                .icon(IconName::Trash)
                                                .when(!armed, |b| b.icon_only())
                                                .small()
                                                .ghost()
                                                .clicked()
                                            {
                                                if armed {
                                                    remove = Some(item.id.clone());
                                                    ui.local_mut(&arm_key, || false, |a| {
                                                        *a = false
                                                    });
                                                } else {
                                                    ui.local_mut(&arm_key, || false, |a| *a = true);
                                                }
                                            }
                                        }
                                        changed |= ui.switch(&mut item.enabled, "").changed();
                                    });
                            });
                        })
                })
            };
            for (slot, item) in slots.into_iter().zip(visible) {
                list[slot] = item;
            }
            if add {
                a.settings_ui.dialog_error.clear();
                ui.open_dialog("action-editor");
                a.settings_ui.action = Some(ActionDefinition {
                    id: format!("custom-{}", uuid::Uuid::new_v4()),
                    name: String::new(),
                    icon: "sparkles".into(),
                    kind: ActionKind::Custom,
                    enabled: list
                        .iter()
                        .filter(|v| v.enabled && v.kind != ActionKind::Ask)
                        .count()
                        < MAX_ENABLED_ACTIONS,
                    order: list.len() as u32,
                    prompt: Some(TEXT_PLACEHOLDER.into()),
                    provider_id: None,
                    model_id: None,
                    thinking_mode: ThinkingMode::Auto,
                    output_mode: ActionOutputMode::Popup,
                });
            }
            if let Some(id) = remove {
                list.retain(|v| v.id != id);
                changed = true;
                if a.settings_ui.action.as_ref().is_some_and(|v| v.id == id) {
                    a.settings_ui.action = None;
                }
            }

            changed |= moved.is_some();
        });
    });
    if ui.dialog_dismissed("action-editor") {
        a.settings_ui.action = None;
        a.settings_ui.dialog_error.clear();
    }
    if let Some(mut draft) = a.settings_ui.action.take() {
        choices[0].1 = "跟随默认模型".into();
        let dialog_title = if list.iter().any(|v| v.id == draft.id) {
            "编辑动作"
        } else {
            "新增动作"
        };
        ui.dialog("action-editor")
            .title(dialog_title)
            .children(|ui| {
                ui.column().w_fill().gap(14).children(|ui| {
                    action_form(ui, &mut draft, &choices);
                    if !a.settings_ui.dialog_error.is_empty() {
                        let danger = ui.theme().danger;
                        ui.text(&a.settings_ui.dialog_error)
                            .text_sm()
                            .text_color(danger)
                            .w_fill();
                    }
                    let save = ui
                        .row()
                        .w_fill()
                        .pt(4)
                        .gap(10)
                        .items_center()
                        .children(|ui| {
                            ui.spacer();
                            if ui.button("取消").ghost().clicked() {
                                a.settings_ui.dialog_error.clear();
                                ui.close_dialog("action-editor");
                            }
                            capsule_button(ui, "保存动作", true)
                        });
                if save {
                    if let Some(prompt) = &mut draft.prompt {
                        for (alias, canonical) in [
                            ("text", TEXT_PLACEHOLDER),
                            ("target_language", TARGET_LANGUAGE_PLACEHOLDER),
                            ("output_language", OUTPUT_LANGUAGE_PLACEHOLDER),
                        ] {
                            let single = format!("{{{alias}}}");
                            *prompt = prompt
                                .replace(&format!("{{{single}}}"), &single)
                                .replace(&single, canonical);
                        }
                    }
                    if let Some(item) = list.iter_mut().find(|v| v.id == draft.id) {
                        draft.enabled = item.enabled;
                        *item = draft.clone();
                    } else {
                        list.push(draft.clone());
                    }
                    changed = true;
                    committed = true;
                }
            });
        });
        if ui.is_dialog_open("action-editor") {
            a.settings_ui.action = Some(draft);
        }
    }
    if changed {
        for (index, item) in list.iter_mut().enumerate() {
            item.order = index as u32;
        }
        if a.apply_settings_update(
            ui,
            SettingsUpdate {
                actions: Some(list),
                ..Default::default()
            },
        ) && committed
        {
            a.settings_ui.action = None;
            ui.close_dialog("action-editor");
        }
    }
}
fn config_box<'u, 'a>(
    box_node: cpui::Container<'u, 'a>,
    t: cpui::Theme,
    active: bool,
) -> cpui::Container<'u, 'a> {
    if active {
        box_node.border(1., t.accent)
    } else {
        box_node.bordered().hover(|s| s.border(1., t.border_strong))
    }
}
fn outlined_box<R>(
    ui: &mut Ui<'_>,
    label: &str,
    radius: f32,
    border: cpui::Color,
    field: impl FnOnce(&mut Ui<'_>) -> R,
) -> R {
    use std::f32::consts::{FRAC_PI_2, PI};
    ui.stack().w_fill().children(|ui| {
        let result = ui.column().w_fill().pt(9).children(field);
        ui.canvas(cpui::Sizing::FILL, cpui::Sizing::FILL)
            .pointer_events_none()
            .paint(|p| {
                let (w, h) = p.size();
                if w < 2. || h <= 11. {
                    return;
                }
                let (x_left, x_right) = (0.5, w - 0.5);
                let (y_top, y_bot) = (9.5, h - 0.5);
                let r = (radius - 0.5)
                    .max(0.)
                    .min((x_right - x_left) / 2.)
                    .min((y_bot - y_top) / 2.);
                let font = cpui::Font::ui(12.);
                let label_w = p.measure(font, label);
                let gap_start = (x_left + r).max(12.);
                let gap_end = (gap_start + label_w + 8.).min(x_right - r);
                let mut path = cpui::Path::new();
                path.move_to(gap_end, y_top);
                if gap_end < x_right - r {
                    path.line_to(x_right - r, y_top);
                }
                path.arc((x_right - r, y_top + r), r, -FRAC_PI_2, 0.)
                    .line_to(x_right, y_bot - r)
                    .arc((x_right - r, y_bot - r), r, 0., FRAC_PI_2)
                    .line_to(x_left + r, y_bot)
                    .arc((x_left + r, y_bot - r), r, FRAC_PI_2, PI)
                    .line_to(x_left, y_top + r)
                    .arc((x_left + r, y_top + r), r, PI, 3. * FRAC_PI_2);
                if x_left + r < gap_start {
                    path.line_to(gap_start, y_top);
                }
                p.stroke_path(&path, cpui::StrokeStyle::new(1.), border);
                p.text(
                    font,
                    (gap_start + 4., 0.),
                    label,
                    p.theme().muted_foreground,
                );
            });
        result
    })
}

fn field_border(t: cpui::Theme, (active, hovered): (bool, bool)) -> cpui::Color {
    if active {
        t.accent
    } else if hovered {
        t.border_strong
    } else {
        t.border
    }
}

fn outlined_input(
    ui: &mut Ui<'_>,
    key: &str,
    label: &str,
    value: &mut String,
    placeholder: &str,
    password: bool,
) {
    outlined_editor(ui, key, label, |ui| {
        let t = ui.theme();
        let (resp, frame) = ui
            .row()
            .w_fill()
            .h(t.control_height)
            .px(12)
            .items_center()
            .bg_surface()
            .rounded(t.radius)
            .children_with_response(|ui| {
                theme::blinking_caret(ui, ("outlined-input", key), |ui| {
                    let input = ui
                        .text_input(value)
                        .unframed()
                        .placeholder(placeholder)
                        .w_fill();
                    if password {
                        input.password().revealable()
                    } else {
                        input
                    }
                    .response()
                })
            });
        theme::focus_input(ui, &frame, &resp);
        (resp.focused(), resp.hovered() || frame.hovered())
    })
}

fn outlined_multiline(
    ui: &mut Ui<'_>,
    key: &str,
    label: &str,
    value: &mut String,
    placeholder: &str,
    rows: u32,
) {
    outlined_editor(ui, key, label, |ui| {
        let t = ui.theme();
        let (resp, frame) = ui
            .row()
            .w_fill()
            .px(12)
            .py(8)
            .bg_surface()
            .rounded(t.radius)
            .children_with_response(|ui| {
                theme::blinking_caret(ui, ("outlined-multiline", key), |ui| {
                    ui.text_input(value)
                        .unframed()
                        .multiline(rows)
                        .placeholder(placeholder)
                        .w_fill()
                        .response()
                })
            });
        theme::focus_input(ui, &frame, &resp);
        (resp.focused(), resp.hovered() || frame.hovered())
    })
}

fn outlined_editor(
    ui: &mut Ui<'_>,
    key: &str,
    label: &str,
    field: impl FnOnce(&mut Ui<'_>) -> (bool, bool),
) {
    let t = ui.theme();
    let state_key = ("outlined-input", &key);
    let state = ui.local(state_key, || (false, false));
    let next = outlined_box(ui, label, t.radius, field_border(t, state), field);
    if state != next {
        ui.local_mut(state_key, || (false, false), |v| *v = next);
        ui.request_repaint();
    }
}

fn segments<T: Copy + Eq>(
    ui: &mut Ui<'_>,
    selected: T,
    options: [(T, &str); 3],
    bordered: bool,
) -> Option<T> {
    let p = theme::palette(ui);
    let mut change = None;
    let active_bg = p.accent_soft;
    let row = ui.row().w_fill().bg_surface().rounded(8).gap(0);
    let row = if bordered { row.bordered() } else { row };
    row.children(|ui| {
        for (index, (mode, label)) in options.into_iter().enumerate() {
            if index != 0 {
                ui.vertical_separator();
            }
            let active = selected == mode;
            let row = ui.row().w_fill().items_center().py(7).gap(4).rounded(7);
            let row = if active {
                row.bg(active_bg)
            } else {
                row.hover(|s| s.bg(p.hover_bg))
            };
            if row
                .children_with_response(|ui| {
                    ui.spacer();
                    if active {
                        ui.icon(IconName::Check).size(14);
                    }
                    ui.text(label).font_medium();
                    ui.spacer();
                })
                .1
                .clicked()
            {
                change = Some(mode);
            }
        }
    });
    change
}
fn action_form(ui: &mut Ui<'_>, item: &mut ActionDefinition, choices: &[(DefaultAiModel, String)]) {
    let p = theme::palette(ui);
    let active_bg = p.accent_soft;
    let t = ui.theme();
    ui.row().w_fill().gap(12).items_end().children(|ui| {
        let was_open = ui.local("action-icon-open", || false);
        let (_, trigger) = config_box(
            ui.row()
                .h(t.control_height)
                .px(12)
                .gap(6)
                .items_center()
                .bg_surface()
                .rounded(t.radius),
            t,
            was_open,
        )
        .children_with_response(|ui| {
            ui.icon(super::icons::action(&item.icon)).size(16);
            ui.text("图标").font_medium();
            ui.icon(IconName::ChevronDown)
                .size(14)
                .text_color(t.muted_foreground);
        });
        let is_open = ui
            .popover(&trigger)
            .w(220)
            .children(|ui| {
                ui.flow().w_fill().gap(6).children(|ui| {
                    for icon in [
                        "sparkles",
                        "globe",
                        "book-open",
                        "file-text",
                        "wand-2",
                        "message-circle",
                        "search",
                        "code",
                        "terminal",
                        "lightbulb",
                        "pen-line",
                    ] {
                        let tile = ui.row().p(8).rounded(6);
                        let tile = if item.icon == icon {
                            tile.bg(active_bg)
                        } else {
                            tile.hover(|s| s.bg(p.hover_bg))
                        };
                        if tile
                            .children_with_response(|ui| {
                                ui.icon(super::icons::action(icon)).size(16);
                            })
                            .1
                            .clicked()
                        {
                            item.icon = icon.into();
                            ui.close_popover();
                        }
                    }
                });
            })
            .is_some();
        if is_open != was_open {
            ui.local_mut("action-icon-open", || false, |open| *open = is_open);
            ui.request_repaint();
        }
        outlined_input(
            ui,
            "action-name",
            "动作名称",
            &mut item.name,
            "例如：总结提炼",
            false,
        );
    });
    if item.kind == ActionKind::Ask {
        ui.text("提问固定使用默认模型，思考模式关闭").muted();
    } else {
        let mut model = DefaultAiModel {
            provider_id: item.provider_id.clone().unwrap_or_default(),
            model_id: item.model_id.clone().unwrap_or_default(),
        };
        if model_select(ui, "action", "使用模型", &mut model, choices, false) {
            item.provider_id = (!model.provider_id.is_empty()).then_some(model.provider_id);
            item.model_id = (!model.model_id.is_empty()).then_some(model.model_id);
        }

        use ThinkingMode::*;
        let selected = match item.thinking_mode {
            Off => Off,
            Auto => Auto,
            _ => High,
        };
        outlined_box(ui, "思考模式", 8., t.border, |ui| {
            if let Some(mode) = segments(
                ui,
                selected,
                [(Off, "关闭"), (Auto, "自动"), (High, "深度思考")],
                false,
            ) {
                item.thinking_mode = mode;
            }
        });
    }
    ui.column().w_fill().gap(6).children(|ui| {
        let prompt = item.prompt.get_or_insert_with(String::new);
        outlined_multiline(
            ui,
            "prompt",
            "提示词模板",
            prompt,
            "请输入提示词模板…",
            6,
        );
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text("插入变量：").text_sm().muted();
            for (variable, display) in [
                (TEXT_PLACEHOLDER, "选中文本"),
                (OUTPUT_LANGUAGE_PLACEHOLDER, "回复语言"),
                (TARGET_LANGUAGE_PLACEHOLDER, "目标语言"),
            ] {
                if variable == TARGET_LANGUAGE_PLACEHOLDER && item.kind != ActionKind::Translate {
                    continue;
                }
                let (_, resp) = ui
                    .row()
                    .rounded_full()
                    .px(10)
                    .py(4)
                    .bg_surface()
                    .bordered()
                    .hover(|s| s.bg(p.hover_bg))
                    .children_with_response(|ui| {
                        ui.text(display).text_sm();
                    });
                ui.tooltip(&resp, format!("插入 {variable}"));
                if resp.clicked() {
                    prompt.push_str(variable);
                }
            }
        });
    });
    use ActionOutputMode::*;
    if item.kind != ActionKind::Ask {
        ui.column().w_fill().gap(6).children(|ui| {
            ui.text("输出方式").font_semibold();
            if let Some(mode) = segments(
                ui,
                item.output_mode,
                [(Popup, "浮窗显示"), (Replace, "直接替换"), (Copy, "仅复制")],
                true,
            ) {
                item.output_mode = mode;
            }
        });
    }
}

impl ProviderForm {
    fn workspace(&self) -> Option<String> {
        (self.kind == ProviderKind::Dsh && !self.workspace.trim().is_empty())
            .then(|| self.workspace.trim().into())
    }
    fn probe(&mut self, a: &mut PopperApp, sync: bool) {
        let started = Instant::now();
        if sync {
            self.syncing = Some(started);
        } else {
            self.testing = Some(started);
        }
        self.probe_status = None;
        a.settings_ui.dialog_error.clear();
        let provider = ProviderConfig {
            id: "draft".into(),
            name: self.name.clone(),
            kind: self.kind,
            base_url: self.url.trim().into(),
            dsh_workspace: self.workspace(),
            enabled: true,
            models: vec![],
        };
        let key = self.api_key.trim().to_owned();
        let service = a.actions.clone();
        let sink = a.sink.clone();
        a.sink.spawn(async move {
            let result = service.probe_provider_draft(provider, key, !sync).await;
            sink.send(UiEvent::DraftProviderProbed {
                sync,
                started,
                result,
            });
        });
    }
    fn save(&self, a: &PopperApp) -> Result<PublicSettings, String> {
        let models: Vec<_> = self
            .models
            .iter()
            .filter(|(_, active)| *active)
            .map(|(m, _)| m.clone())
            .collect();
        if let Some(id) = &self.id {
            let workspace = self.workspace();
            let mut settings = a
                .settings
                .update_provider(
                    id,
                    UpdateProviderInput {
                        name: Some(self.name.clone()),
                        base_url: Some(self.url.clone()),
                        kind: Some(self.kind),
                        dsh_workspace: workspace.clone(),
                        models: Some(models),
                    },
                )
                .map_err(|e| e.to_string())?;
            // update_provider treats None as an unchanged workspace.
            if workspace.is_none()
                && settings
                    .providers
                    .iter()
                    .any(|p| &p.id == id && p.dsh_workspace.is_some())
            {
                let mut list = a.settings.get_settings().providers;
                if let Some(p) = list.iter_mut().find(|p| &p.id == id) {
                    p.dsh_workspace = None;
                    settings = a
                        .settings
                        .update(SettingsUpdate {
                            providers: Some(list),
                            ..Default::default()
                        })
                        .map_err(|e| e.to_string())?;
                }
            }
            let next_key = self.api_key.trim();
            if self.original_api_key.as_deref() != Some(next_key) {
                if !next_key.is_empty() {
                    settings = a
                        .settings
                        .set_provider_api_key(id, next_key)
                        .map_err(|e| e.to_string())?;
                } else if self.original_api_key.is_some() {
                    settings = a
                        .settings
                        .clear_provider_api_key(id)
                        .map_err(|e| e.to_string())?;
                }
            }
            return Ok(settings);
        }
        let mut settings = a
            .settings
            .create_provider(CreateProviderInput {
                name: self.name.clone(),
                kind: self.kind,
                base_url: self.url.clone(),
                dsh_workspace: self.workspace(),
            })
            .map_err(|e| e.to_string())?;
        let id = settings
            .providers
            .last()
            .ok_or("未找到新服务商")?
            .id
            .clone();
        let result = (|| {
            if !self.api_key.trim().is_empty() {
                settings = a.settings.set_provider_api_key(&id, self.api_key.trim())?;
            }
            if !models.is_empty() {
                settings = a.settings.update_provider(
                    &id,
                    UpdateProviderInput {
                        models: Some(models),
                        ..Default::default()
                    },
                )?;
            }
            Ok::<_, popper_core::settings::SettingsError>(settings)
        })();
        result.map_err(|e| match a.settings.delete_provider(&id) {
            Ok(_) => e.to_string(),
            Err(cleanup) => format!("{e}，清理失败：{cleanup}"),
        })
    }
}
fn add_provider(ui: &mut Ui<'_>, a: &mut PopperApp, f: &mut ProviderForm) {
    let p = theme::palette(ui);
    let active_bg = p.accent_soft;
    ui.column().w_fill().gap(5).children(|ui| {
        ui.text("接口类型").font_semibold();
        ui.row()
            .w_fill()
            .bg_surface()
            .bordered()
            .rounded(8)
            .gap(0)
            .children(|ui| {
                for (kind, label) in [
                    (ProviderKind::Openai, "OpenAI 兼容"),
                    (ProviderKind::Dsh, "DSH 网关"),
                ] {
                    if kind == ProviderKind::Dsh {
                        ui.vertical_separator();
                    }
                    let active = f.kind == kind;
                    let row = ui.row().w_fill().items_center().py(7).gap(5).rounded(7);
                    let row = if active {
                        row.bg(active_bg)
                    } else {
                        row.hover(|s| s.bg(p.hover_bg))
                    };
                    if row
                        .children_with_response(|ui| {
                            ui.spacer();
                            if active {
                                ui.icon(IconName::Check).size(14);
                            }
                            ui.text(label).font_medium();
                            ui.spacer();
                        })
                        .1
                        .clicked()
                    {
                        f.kind = kind;
                    }
                }
            });
    });
    let dsh = f.kind == ProviderKind::Dsh;
    for (label, value, hint) in [
        ("服务商名称", &mut f.name, "例如：Custom OpenAI"),
        (
            "API Base URL",
            &mut f.url,
            if dsh {
                "http://127.0.0.1:4096"
            } else {
                "https://api.example.com/v1"
            },
        ),
    ]
    .into_iter()
    .chain(dsh.then_some(("DSH 工作区（可选）", &mut f.workspace, "例如：/workspace")))
    {
        outlined_input(ui, label, label, value, hint, false);
    }
    outlined_input(
        ui,
        "api-key",
        "API Key",
        &mut f.api_key,
        "请输入 API 密钥",
        true,
    );
    ui.column().w_fill().gap(5).children(|ui| {
        ui.text("模型列表").font_semibold();
        let t = ui.theme();
        let was_focused = ui.local("draft-models-focused", || false);
        let focused = config_box(
            ui.column().w_fill().bg_surface().rounded(10).gap(0),
            t,
            was_focused,
        )
        .children(|ui| draft_models(ui, a, f));
        if focused != was_focused {
            ui.local_mut("draft-models-focused", || false, |v| *v = focused);
            ui.request_repaint();
        }
    });
    ui.row()
        .w_fill()
        .pt(4)
        .gap(10)
        .items_center()
        .children(|ui| {
            use cpui_icon::prelude::*;
            let plug = ui.icon_bitmap(Lucide::Plug, 16., ui.theme().foreground);
            let button = ui.button("测试连接");
            let button = if let Ok(icon) = plug {
                button.icon(&icon)
            } else {
                button
            };
            if button.ghost().w(96).loading(f.testing.is_some()).clicked() {
                f.probe(a, false);
            }
            let (ok, text) = f
                .probe_status
                .as_ref()
                .filter(|(_, text)| !text.is_empty())
                .map_or((false, a.settings_ui.dialog_error.as_str()), |(ok, text)| {
                    (*ok, text.as_str())
                });
            if text.is_empty() {
                ui.spacer();
            } else {
                let color = if ok {
                    ui.theme().success
                } else {
                    ui.theme().danger
                };
                ui.text(text)
                    .text_sm()
                    .text_color(color)
                    .w_fill()
                    .truncate()
                    .tooltip(text);
            }
            if ui.button("取消").ghost().clicked() {
                a.settings_ui.dialog_error.clear();
                ui.close_dialog("add-provider");
            }
            if capsule_button(ui, "保存服务商", true) {
                f.probe_status = None;
                match f.save(a) {
                    Ok(settings) => {
                        a.settings_ui.dialog_error.clear();
                        a.accept_settings(ui, Ok::<_, String>(settings));
                        ui.close_dialog("add-provider");
                    }
                    Err(e) => a.settings_ui.dialog_error = e,
                }
            }
        });
}

fn draft_models(ui: &mut Ui<'_>, a: &mut PopperApp, f: &mut ProviderForm) -> bool {
    let (input, frame) = ui
        .row()
        .w_fill()
        .px(10)
        .py(6)
        .gap(6)
        .items_center()
        .children_with_response(|ui| {
            let input = theme::blinking_caret(ui, "provider-model-input", |ui| {
                ui.text_input(&mut f.model_input)
                    .unframed()
                    .placeholder("搜索或手动添加模型 ID")
                    .w_fill()
                    .response()
            });
            let enter = input.focused() && ui.input().preedit.is_empty() && input.submitted();
            let id = f.model_input.trim();
            if !id.is_empty() {
                let existing = f.models.iter_mut().find(|(m, _)| m.id == id);
                if enter
                    || (existing.is_none()
                        && ui
                            .button("添加模型")
                            .icon(IconName::Plus)
                            .icon_only()
                            .tooltip("添加模型")
                            .ghost()
                            .small()
                            .clicked())
                {
                    if let Some((_, active)) = existing {
                        *active = true;
                    } else {
                        f.models.push((
                            ProviderModel {
                                id: id.into(),
                                name: id.into(),
                                thinking_levels: vec![],
                                thinking_capability: None,
                            },
                            true,
                        ));
                    }
                    f.model_input.clear();
                }
            }
            if ui.with_theme(
                cpui::Theme {
                    radius: 18.,
                    ..ui.theme()
                },
                |ui| {
                    ui.button("同步模型")
                        .icon(IconName::Refresh)
                        .small()
                        .loading(f.syncing.is_some())
                        .clicked()
                },
            ) {
                f.probe(a, true);
            }
            input
        });
    theme::focus_input(ui, &frame, &input);
    let focused = input.focused();
    ui.separator();
    let query = f.model_input.trim().to_lowercase();
    ui.column().w_fill().p(10).children(|ui| {
        let count = f.models.len();
        let chips = |ui: &mut Ui<'_>| {
            ui.flow().w_fill().gap(8).children(|ui| {
                let mut matched = false;
                for (m, active) in &mut f.models {
                    if !m.id.to_lowercase().contains(&query) {
                        continue;
                    }
                    matched = true;
                    if ui
                        .row()
                        .rounded_full()
                        .px(10)
                        .py(4)
                        .gap(5)
                        .items_center()
                        .bg_surface()
                        .bordered()
                        .children_with_response(|ui| {
                            if *active {
                                ui.icon(IconName::Check).size(13);
                                ui.text(&m.id).text_sm();
                            } else {
                                ui.text(&m.id).text_sm().muted();
                            }
                        })
                        .1
                        .clicked()
                    {
                        *active = !*active;
                    }
                }
                if f.models.is_empty() {
                    ui.text("输入模型 ID 按回车添加，或点击「同步模型」获取")
                        .text_sm()
                        .muted();
                } else if !matched {
                    ui.text(format!("按 Enter 添加模型「{}」", f.model_input.trim()))
                        .text_sm()
                        .muted();
                }
            });
        };
        ui.scroll()
            .w_fill()
            .h(if count == 0 {
                46
            } else if count > 6 && f.kind != ProviderKind::Dsh {
                136
            } else {
                78
            })
            .children(chips);
    });
    focused
}
