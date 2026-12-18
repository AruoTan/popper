use crate::theme::{self, PillTone::*};
use crate::{app::PopperApp, bridge::UiEvent, platform};
use cpui::IconName;
use cpui::{KeyCode, Ui};
use popper_core::{action_sink::ActionEventSink, models::*, selection::SelectionMonitor};
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

#[derive(Default)]
pub struct SettingsUiState {
    pub(crate) section: SettingsSection,
    page: ActionPage,
    search: String,
    action_search: String,
    auto_start: Option<bool>,
    screen_edit: Option<bool>,
    capture: Option<CaptureSettings>,
    models: HashMap<String, String>,
    key: Option<(String, String)>,
    confirm: Option<String>,
    pub status: String,
    pub tests: HashMap<String, Instant>,
    pub syncing: HashSet<String>,
    shortcut: Option<String>,
    recording: bool,
    provider: ProviderForm,
    action: Option<ActionDefinition>,
    application: String,
    token: String,
    eudic: Option<bool>,
}
impl SettingsUiState {
    pub fn close(&mut self) {
        self.key = None;
        self.provider.id = None;
        self.shortcut = None;
        self.auto_start = None;
        self.screen_edit = None;
        self.token.clear();
        self.recording = false;
        self.confirm = None;
        self.action = None;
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
enum ActionPage {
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
    use SettingsSection::*;
    let p = theme::palette(ui);
    let t = ui.theme();
    if let Some(f) = a.settings_focus.take() {
        a.settings_ui.close();
        ui.close_dialog("add-provider");
        ui.close_dialog("provider-config");
        ui.close_dialog("about-popper");
        a.settings_ui.search.clear();
        ui.close_dialog("action-editor");
        a.settings_ui.section = match f.as_str() {
            "actions" | "result" | "filter" => Actions,
            "screen" => Screen,
            "translate" | "language" => Language,
            _ => General,
        };
        a.settings_ui.page = match f.as_str() {
            "result" => ActionPage::Result,
            "filter" => ActionPage::Filter,
            _ => ActionPage::Actions,
        };
    }
    let col_w = (ui.window_size().0 - 188. - 48.).clamp(480., 620.);
    let c = |light, dark| cpui::Color::hex(if t.is_dark() { dark } else { light });
    let active_bg = if t.is_dark() {
        cpui::Color::hex(0x4a90ff).alpha(0.22)
    } else {
        cpui::Color::hex(0xe3effe)
    };
    let blue = c(0x1d68e5, 0x7cb0ff);
    ui.column().w_fill().h_fill().gap(0).children(|ui| {
        ui.row().w_fill().h(52).gap(0).bg_surface().children(|ui| {
            ui.row().w(188).px(16).gap(8).children(|ui| {
                theme::popper_icon(ui, 22.);
                ui.text("Popper").text_size(16).font_bold();
            });
            ui.vertical_separator();
            ui.row().w_fill().px(20).gap(10).children(|ui| {
                ui.spacer();
                ui.row()
                    .w(216)
                    .px(8)
                    .gap(5)
                    .bg_muted()
                    .rounded_md()
                    .children(|ui| {
                        ui.icon(IconName::Search)
                            .size(15)
                            .text_color(t.muted_foreground);
                        let mut search_theme = t;
                        search_theme.surface = t.muted;
                        search_theme.border = t.muted;
                        ui.with_theme(search_theme, |ui| {
                            ui.text_input(&mut a.settings_ui.search)
                                .w_fill()
                                .placeholder("搜索设置...");
                        });
                    });
                if ui
                    .button("关于 Popper")
                    .icon(IconName::Help)
                    .icon_only()
                    .ghost()
                    .tooltip("关于 Popper")
                    .clicked()
                {
                    ui.open_dialog("about-popper");
                }
            });
        });
        ui.separator();
        ui.row().w_fill().h_fill().gap(0).children(|ui| {
            ui.column()
                .w(188)
                .h_fill()
                .bg(c(0xfafbfc, 0x181a1f))
                .px(12)
                .py(14)
                .gap(4)
                .children(|ui| {
                    for (section, icon, title) in [
                        (General, IconName::Settings, "通用"),
                        (Actions, IconName::Zap, "动作"),
                        (Language, IconName::Globe, "语言"),
                        (Screen, IconName::Monitor, "屏幕"),
                    ] {
                        let active = section == a.settings_ui.section;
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
                .bg(c(0xf7f8fa, 0x14161a))
                .items_center()
                .gap(0)
                .children(|ui| {
                    search_results(ui, &mut a.settings_ui, col_w);
                    for guidance in [true, false] {
                        let msg = if guidance {
                            a.settings_guidance.as_deref().unwrap_or_default()
                        } else {
                            &a.settings_ui.status
                        };
                        if msg.is_empty() {
                            continue;
                        }
                        let dismiss =
                            ui.row()
                                .w(col_w)
                                .px(28)
                                .py(5)
                                .gap(8)
                                .bg_muted()
                                .children(|ui| {
                                    if guidance || msg.ends_with("请求中…") {
                                        theme::pill(ui, "提示", Accent);
                                    } else if [
                                        "已保存",
                                        "连接成功",
                                        "已同步",
                                        "DSH ·",
                                        "选区监听运行正常",
                                    ]
                                    .iter()
                                    .any(|p| msg.starts_with(p))
                                    {
                                        theme::pill(ui, "成功", Success);
                                    } else {
                                        theme::pill(ui, "错误", Danger);
                                    }
                                    ui.text(msg).text_sm().w_fill().line_clamp(2);
                                    ui.button("×").small().ghost().clicked()
                                });
                        if dismiss {
                            if guidance {
                                a.settings_guidance = None;
                            } else {
                                a.settings_ui.status.clear();
                            }
                        }
                    }
                    ui.key(a.settings_ui.section, |ui| {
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
                if ui
                    .button("退出 Popper")
                    .icon(IconName::LogOut)
                    .danger()
                    .clicked()
                {
                    ui.quit();
                }
            });
        });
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
                "系统托盘",
                "system tray 后台静默运行",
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
                "selection actions 全局弹窗",
                Actions,
                ActionPage::Actions,
            ),
            ("结果窗口", "result window", Actions, ActionPage::Result),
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
                "截图快捷键",
                "screenshot capture shortcut hotkey",
                Screen,
                ActionPage::Actions,
            ),
            (
                "贴图快捷键",
                "pin paste shortcut hotkey",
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
            ui.button("移除")
                .icon(icon)
                .icon_only()
                .tooltip("移除")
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
fn kbd(ui: &mut Ui<'_>, text: &str) {
    let text = if text.trim().is_empty() {
        "未设置"
    } else {
        text
    };
    ui.row()
        .bg_surface()
        .bordered()
        .rounded(7)
        .px(9)
        .py(4)
        .children(|ui| {
            ui.text(text.replace('+', " + ")).text_sm().font_medium();
        });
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
                    a.settings_ui.status = "已保存".into();
                }
                Err(err) => a.settings_ui.status = err,
            }
        }
        ui.separator();
        let mut tray = a.public_settings.tray_enabled;
        ui.row().w_fill().py(12).children(|ui| {
            label(ui, "后台静默运行", "关闭主窗口时保持在系统托盘运行");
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

fn shortcut(ui: &mut Ui<'_>, a: &mut PopperApp) {
    if a.settings_ui.shortcut.is_none() {
        ui.row().w_fill().gap(6).children(|ui| {
            kbd(ui, &a.public_settings.quick_ask_shortcut);
            if ui
                .button("修改")
                .tooltip("修改")
                .icon(IconName::Edit)
                .icon_only()
                .small()
                .ghost()
                .clicked()
            {
                a.settings_ui.shortcut = Some(a.public_settings.quick_ask_shortcut.clone());
            }
        });
        if let Some(err) = &a.diagnostics.shortcut {
            ui.text(err).text_sm().w_fill();
        }
        return;
    }
    if a.settings_ui.recording {
        theme::pill(ui, "请按下组合键…", Warning);
    }
    let st = &mut a.settings_ui;
    let input = st
        .shortcut
        .get_or_insert_with(|| a.public_settings.quick_ask_shortcut.clone());
    let mut save = false;
    if st.recording
        && let Some(key) = ui.input().shortcuts.first()
    {
        st.recording = false;
        *input = record(*key);
        save = true;
    }
    ui.row().w_fill().gap(6).children(|ui| {
        ui.text_input(input).w_fill();
    });
    ui.row().gap(4).children(|ui| {
        if ui
            .button(if st.recording {
                "取消录制"
            } else {
                "录制"
            })
            .clicked()
        {
            st.recording = !st.recording;
        }
        if ui.button("保存").clicked() {
            save = true;
        }
        if ui.button("恢复默认").small().clicked() {
            *input = default_quick_ask_shortcut();
            save = true;
        }
    });
    if link(ui, "取消") {
        st.shortcut = None;
        st.recording = false;
        return;
    }
    if save {
        let value = input.clone();
        if popper_core::quick_ask::valid_shortcut(&value) {
            st.shortcut = None;
            st.recording = false;
            a.apply_settings_update(
                ui,
                SettingsUpdate {
                    quick_ask_shortcut: Some(value),
                    ..Default::default()
                },
            );
        } else {
            a.settings_ui.status = "无效组合键，请使用 Control+Shift+Space 等格式".into();
        }
    }
}
fn result(ui: &mut Ui<'_>, a: &mut PopperApp) {
    let mut r = a.public_settings.result.clone();
    setting(
        ui,
        "默认置顶",
        "新结果窗口保持在其他窗口上方",
        |ui| {
            ui.switch(&mut r.default_pinned, "");
        },
    );
    ui.separator();
    setting(
        ui,
        "窗口关闭方式",
        "选择何时隐藏结果窗口",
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
    setting(ui, "字体大小", "调整结果正文的字号", |ui| {
        ui.slider(&mut r.font_size, 12..=24).w(160);
        ui.text(format!("{} px", r.font_size));
    });
    ui.separator();
    setting(
        ui,
        "窗口尺寸记忆",
        "清除上次保存的窗口尺寸",
        |ui| {
            if ui.button("重置默认尺寸").clicked() {
                a.accept_settings(ui, a.settings.clear_result_last_size());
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
    ui.with_theme(
        cpui::Theme {
            radius: 18.,
            ..ui.theme()
        },
        |ui| {
            let button = ui.button(label);
            if primary {
                button.primary()
            } else {
                button.outline()
            }
            .clicked()
        },
    )
}
fn screen(ui: &mut Ui<'_>, a: &mut PopperApp) {
    use cpui::Color;
    let bg = Color::hex(if ui.theme().is_dark() {
        0x242934
    } else {
        0xeaeef4
    });
    ui.row()
        .w_fill()
        .bg(bg)
        .rounded(10)
        .px(14)
        .py(11)
        .gap(8)
        .children(|ui| {
            ui.icon(IconName::Info).size(16.);
            ui.text("CPUI 版屏幕捕捉与贴图将在 Phase 2 接入。现在可以预先保存截图与标注配置。")
                .text_sm()
                .w_fill();
        });
    let st = &mut a.settings_ui;
    let c = st
        .capture
        .get_or_insert_with(|| a.public_settings.capture.clone());
    card(ui, |ui| {
        for (paste, title, detail, input) in [
            (false, "截图快捷键", "启动屏幕区域截图", &mut c.shortcut),
            (
                true,
                "贴图快捷键",
                "将截图作为悬浮窗贴在屏幕上",
                &mut c.paste_shortcut,
            ),
        ] {
            setting(ui, title, detail, |ui| {
                if st.screen_edit == Some(paste) {
                    ui.text_input(input).w(180);
                    if link(ui, "完成") {
                        st.screen_edit = None;
                    }
                } else {
                    kbd(ui, input);
                    if link(ui, "修改") {
                        st.screen_edit = Some(paste);
                    }
                }
            });
            ui.separator();
        }
        setting(
            ui,
            "默认标注颜色",
            "画笔、文本和框选的初始标注颜色",
            |ui| {
                const COLORS: [&str; 6] = [
                    "#FF3B30", "#FF9500", "#FFCC00", "#34C759", "#007AFF", "#AF52DE",
                ];
                let hex = c.color.trim().trim_start_matches('#');
                let dot = if hex.len() == 6 {
                    u32::from_str_radix(hex, 16).ok().map(Color::hex)
                } else {
                    None
                };
                let color = dot.unwrap_or(ui.theme().muted_foreground);
                ui.row()
                    .rounded_full()
                    .bg_muted()
                    .px(10)
                    .py(3)
                    .gap(6)
                    .children(|ui| {
                        ui.row()
                            .w(14)
                            .h(14)
                            .rounded_full()
                            .bg(color)
                            .children(|_| {});
                        ui.text_input(&mut c.color).w(100);
                    });
                if ui
                    .button("切换预设颜色")
                    .tooltip("切换预设颜色")
                    .icon(IconName::Palette)
                    .icon_only()
                    .ghost()
                    .clicked()
                {
                    let next = COLORS
                        .iter()
                        .position(|v| v.eq_ignore_ascii_case(&c.color))
                        .map_or(0, |i| (i + 1) % COLORS.len());
                    c.color = COLORS[next].into();
                }
            },
        );
        ui.separator();
        setting(
            ui,
            "默认线宽",
            "画笔与形状标注的默认线条宽度",
            |ui| {
                ui.slider(&mut c.line_width, 1..=12).w(160);
                ui.text(format!("{} px", c.line_width));
            },
        );
    });
    let (reset, save) = ui.row().w_fill().gap(10).children(|ui| {
        ui.spacer();
        (
            capsule_button(ui, "还原", false),
            capsule_button(ui, "保存屏幕设置", true),
        )
    });
    let update = SettingsUpdate {
        capture: Some(c.clone()),
        ..Default::default()
    };
    if reset || (save && a.apply_settings_update(ui, update)) {
        a.settings_ui.capture = None;
        a.settings_ui.screen_edit = None;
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
            ui.text("Authorization Token").font_medium();
            let (save, clear) = ui.row().w_fill().gap(8).children(|ui| {
                ui.text_input(&mut st.token)
                    .password()
                    .placeholder("Authorization Token")
                    .w_fill();
                (
                    capsule_button(ui, "保存授权", true),
                    capsule_button(ui, "清除授权", false),
                )
            });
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
fn chips<T>(ui: &mut Ui<'_>, items: &mut Vec<T>, name: impl Fn(&T) -> &str) {
    ui.flow().w_fill().gap(6).children(|ui| {
        let p = theme::palette(ui);
        items.retain(|item| {
            ui.row()
                .bg(p.inset_bg)
                .bordered()
                .hover(|s| s.bg(p.accent_soft).border(1., p.accent_border))
                .rounded_full()
                .px(8)
                .gap(4)
                .children(|ui| {
                    ui.text(name(item)).text_sm();
                    !danger_link(ui, "", IconName::Close)
                })
        });
    });
}
fn filter(ui: &mut Ui<'_>, a: &mut PopperApp) {
    let mut f = a.public_settings.filter.clone();
    ui.text("决定哪些应用可以触发划词工具栏。").muted();
    ui.select(
        &mut f.mode,
        &[
            (FilterMode::Default, "默认"),
            (FilterMode::Whitelist, "仅允许列表中的应用"),
            (FilterMode::Blacklist, "排除列表中的应用"),
        ],
    );

    chips(ui, &mut f.applications, |v| v);
    let input = &mut a.settings_ui.application;
    let inset = theme::palette(ui).inset_bg;
    let add = ui
        .row()
        .bg(inset)
        .rounded_md()
        .p(6)
        .w_fill()
        .gap(8)
        .children(|ui| {
            ui.text_input(input)
                .placeholder("应用标识或进程名")
                .w_fill();
            ui.button("添加")
                .icon(IconName::Plus)
                .primary()
                .disabled(input.trim().is_empty())
                .clicked()
        });
    if add {
        f.applications.push(input.trim().into());
    }
    if f != a.public_settings.filter
        && a.apply_settings_update(
            ui,
            SettingsUpdate {
                filter: Some(f),
                ..Default::default()
            },
        )
        && add
    {
        a.settings_ui.application.clear();
    }
}
#[derive(Default)]
struct ProviderForm {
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
                a.settings_ui.status.clear();
                ui.open_dialog("add-provider");
            }
        });
        for p in a.public_settings.providers.clone() {
            ui.key(&p.id, |ui| provider_card(ui, a, &p));
        }
    });
    let mut f = std::mem::take(&mut a.settings_ui.provider);
    ui.dialog("add-provider")
        .title("添加 AI 服务商")
        .children(|ui| {
            ui.column().w(400).gap(10).children(|ui| {
                provider_form(ui, a, &mut f);
                provider_status(ui, a);
            });
        });
    let height = (ui.window_size().1 - 148.).clamp(180., 480.);
    ui.dialog("provider-config")
        .title("配置 AI 服务商")
        .children(|ui| {
            let Some(p) = a
                .public_settings
                .providers
                .iter()
                .find(|p| Some(&p.id) == f.id.as_ref())
                .cloned()
            else {
                ui.close_dialog("provider-config");
                return;
            };
            ui.scroll().w(500).h(height).children(|ui| {
                ui.column().w_fill().gap(12).px(8).children(|ui| {
                    provider_form(ui, a, &mut f);
                    ui.separator();
                    provider_details(ui, a, &p);
                });
            });
            ui.column().w(500).gap(8).children(|ui| {
                provider_status(ui, a);
                provider_footer(ui, a, &p.id);
            });
        });
    if !ui.is_dialog_open("provider-config") {
        a.settings_ui.key = None;
        a.settings_ui.confirm = None;
    }
    a.settings_ui.provider = f;
}
fn provider_status(ui: &mut Ui<'_>, a: &PopperApp) {
    if !a.settings_ui.status.is_empty() {
        ui.text(&a.settings_ui.status)
            .w_fill()
            .text_sm()
            .muted()
            .line_clamp(2);
    }
}
fn provider_form(ui: &mut Ui<'_>, a: &mut PopperApp, f: &mut ProviderForm) {
    if f.id.is_none() {
        ui.select(
            &mut f.kind,
            &[
                (ProviderKind::Openai, "OpenAI 兼容"),
                (ProviderKind::Dsh, "DSH"),
            ],
        );
    } else {
        theme::pill(
            ui,
            if f.kind == ProviderKind::Dsh {
                "DSH"
            } else {
                "OpenAI"
            },
            Accent,
        );
    }
    ui.text("服务商名称").font_medium();
    ui.text_input(&mut f.name)
        .placeholder("服务商名称")
        .w_fill();
    ui.text("Base URL").font_medium();
    ui.text_input(&mut f.url).placeholder("Base URL").w_fill();
    if f.kind == ProviderKind::Dsh {
        ui.text("DSH 工作区").font_medium();
        ui.text_input(&mut f.workspace)
            .placeholder("工作区（可选，例如 /workspace）")
            .w_fill();
    }
    let workspace = (f.kind == ProviderKind::Dsh && !f.workspace.trim().is_empty())
        .then(|| f.workspace.clone());

    ui.row().w_fill().gap(8).children(|ui| {
        ui.spacer();
        if f.id.is_none() && ui.button("取消").clicked() {
            ui.close_dialog("add-provider");
        }
        if ui.button("保存服务商").primary().clicked() {
            let ok = if let Some(id) = &f.id {
                let mut list = a.settings.get_settings().providers;
                if let Some(p) = list.iter_mut().find(|p| &p.id == id) {
                    p.name = f.name.clone();
                    p.base_url = f.url.clone();
                    p.dsh_workspace = workspace;
                }
                a.apply_settings_update(
                    ui,
                    SettingsUpdate {
                        providers: Some(list),
                        ..Default::default()
                    },
                )
            } else {
                a.accept_settings(
                    ui,
                    a.settings.create_provider(CreateProviderInput {
                        name: f.name.clone(),
                        base_url: f.url.clone(),
                        kind: f.kind,
                        dsh_workspace: workspace,
                    }),
                )
            };
            if ok && f.id.is_none() {
                ui.close_dialog("add-provider");
            }
        }
    });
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
            theme::icon_well(
                ui,
                if dsh {
                    IconName::Server
                } else {
                    IconName::Globe
                },
                Neutral,
                36.,
            );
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
            let (state, tone) = if !p.enabled {
                ("未启用", Neutral)
            } else if p.key_configured || local {
                ("已配置", Success)
            } else {
                ("未配置", Warning)
            };
            theme::pill(ui, state, tone);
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
            if edit || delete {
                a.settings_ui.provider = ProviderForm {
                    id: Some(id.clone()),
                    kind: p.kind,
                    name: p.name.clone(),
                    url: p.base_url.clone(),
                    workspace: p.dsh_workspace.clone().unwrap_or_default(),
                };

                a.settings_ui.status.clear();
                a.settings_ui.confirm = delete.then(|| id.clone());
                ui.open_dialog("provider-config");
            }
        });
}
fn provider_footer(ui: &mut Ui<'_>, a: &mut PopperApp, id: &str) {
    if a.settings_ui.confirm.as_deref() == Some(id) {
        let deleted = ui.row().gap(8).children(|ui| {
            if ui.button("取消").clicked() {
                a.settings_ui.confirm = None;
            }
            ui.button("确认删除服务商及其密钥")
                .icon(IconName::Trash)
                .danger()
                .clicked()
                && a.accept_settings(ui, a.settings.delete_provider(id))
        });
        if deleted {
            a.settings_ui.confirm = None;
            a.settings_ui.key = None;
            a.settings_ui.models.remove(id);

            ui.close_dialog("provider-config");
        }
    } else {
        ui.row().w_fill().gap(8).children(|ui| {
            if danger_link(ui, "删除服务商", IconName::Trash) {
                a.settings_ui.confirm = Some(id.to_owned());
            }
            ui.spacer();
            if ui.button("完成").clicked() {
                ui.close_dialog("provider-config");
            }
        });
    }
}
fn provider_details(ui: &mut Ui<'_>, a: &mut PopperApp, p: &PublicProviderConfig) {
    let id = &p.id;
    provider_tasks(ui, a, p);
    if a.settings_ui
        .key
        .as_ref()
        .is_some_and(|(owner, _)| owner == id)
    {
        let (save, clear) = ui.row().w_fill().gap(6).children(|ui| {
            if let Some((_, key)) = &mut a.settings_ui.key {
                ui.text_input(key).placeholder("API Key").w_fill();
            }
            (
                ui.button("保存密钥")
                    .icon(IconName::Key)
                    .primary()
                    .clicked(),
                ui.button("清除密钥").icon(IconName::Trash).clicked(),
            )
        });
        if let Some((_, key)) = &a.settings_ui.key
            && (save || clear)
        {
            let res = if clear {
                a.settings.clear_provider_api_key(id)
            } else {
                a.settings.set_provider_api_key(id, key.trim())
            };
            if a.accept_settings(ui, res) {
                a.settings_ui.key = None;
            }
        }
    }
    ui.separator();
    ui.text("可用模型").font_semibold();
    let mut models = p.models.clone();
    if models.is_empty() {
        ui.text("尚未同步模型，可点击「同步模型」或手动添加")
            .muted()
            .text_sm();
    } else {
        chips(ui, &mut models, |m| &m.name);
    }
    let input = a.settings_ui.models.entry(id.clone()).or_default();
    let inset = theme::palette(ui).inset_bg;
    let add = ui
        .row()
        .bg(inset)
        .rounded_md()
        .p(6)
        .w_fill()
        .gap(8)
        .children(|ui| {
            ui.text_input(input)
                .small()
                .placeholder("手动添加模型 ID")
                .w_fill();
            ui.button("添加")
                .icon(IconName::Plus)
                .primary()
                .small()
                .disabled(input.trim().is_empty())
                .clicked()
        });
    if add {
        models.push(ProviderModel {
            id: input.trim().into(),
            name: input.trim().into(),
            thinking_levels: vec![],
            thinking_capability: None,
        });
    }
    if models != p.models
        && a.accept_settings(
            ui,
            a.settings.update_provider(
                id,
                UpdateProviderInput {
                    models: Some(models),
                    ..Default::default()
                },
            ),
        )
        && add
    {
        a.settings_ui.models.remove(id);
    }
}
fn provider_tasks(ui: &mut Ui<'_>, a: &mut PopperApp, p: &PublicProviderConfig) {
    ui.row().gap(8).children(|ui| {
        let id = p.id.clone();

        let open = a
            .settings_ui
            .key
            .as_ref()
            .is_some_and(|(owner, _)| owner == &id);
        if ui
            .button(if open {
                "收起密钥"
            } else {
                "查看 API Key"
            })
            .icon(IconName::Key)
            .clicked()
        {
            a.settings_ui.key = None;
            if !open {
                match a.settings.get_api_key(&id) {
                    Ok(k) => a.settings_ui.key = Some((id.clone(), k.unwrap_or_default())),
                    Err(e) => a.settings_ui.status = e.to_string(),
                }
            }
        }
        let testing = a.settings_ui.tests.contains_key(&id);
        let syncing = a.settings_ui.syncing.contains(&id);
        let test = ui
            .button(if testing {
                "测试中…"
            } else {
                "测试连接"
            })
            .icon(IconName::Wifi)
            .disabled(testing || syncing)
            .clicked();
        let sync = ui
            .button(if syncing {
                "同步中…"
            } else {
                "同步模型"
            })
            .icon(IconName::Refresh)
            .disabled(testing || syncing)
            .clicked();
        if test || sync {
            if test {
                a.settings_ui.tests.insert(id.clone(), Instant::now());
            } else {
                a.settings_ui.syncing.insert(id.clone());
            }
            a.settings_ui.status = format!("{} · 请求中…", p.name);
            let service = a.actions.clone();
            let sink = a.sink.clone();
            a.sink.spawn(async move {
                sink.send(if test {
                    UiEvent::ProviderTested {
                        result: service.test_provider_connection(&id).await,
                        provider_id: id,
                    }
                } else {
                    UiEvent::ProviderModelsSynced {
                        result: service.sync_provider_models(&id).await,
                        provider_id: id,
                    }
                });
            });
        }
    });
    if p.kind != ProviderKind::Dsh {
        return;
    }

    for session in &a.result_sessions {
        let session_id = session.session_id.clone();
        let Some((provider_id, model)) = a.actions.session_route(&session_id) else {
            continue;
        };
        if provider_id != p.id {
            continue;
        }
        let Some(snapshot) = a.actions.get_snapshot(&session_id) else {
            continue;
        };

        let (load, save) = ui.row().w_fill().gap(6).children(|ui| {
            ui.text(format!("DSH · {model} · {session_id}"))
                .w_fill()
                .truncate();
            let load = ui.button("加载会话").clicked();
            let save = ui.button("保存会话").clicked();
            (load, save)
        });
        if load || save {
            let service = a.actions.clone();
            let sink = a.sink.clone();
            a.sink.spawn(async move {
                let state = if save {
                    service
                        .save_dsh_session(&session_id, &snapshot.request_id)
                        .await
                } else {
                    service
                        .dsh_session_state(&session_id, &snapshot.request_id)
                        .await
                        .and_then(|v| v.ok_or_else(|| "尚无 DSH 会话".to_string()))
                };
                sink.send(UiEvent::DshSessionLoaded {
                    session_id,
                    provider_id,
                    state,
                });
            });
        }
    }
}

fn actions(ui: &mut Ui<'_>, a: &mut PopperApp) {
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

    let t = ui.theme();
    let p = theme::palette(ui);
    card(ui, |ui| {
        ui.row().w_fill().px(16).py(10).gap(8).children(|ui| {
            ui.text("全局弹窗").font_semibold();
            ui.spacer();
            ui.text(if a.actions_enabled {
                "功能已启用"
            } else {
                "功能已停用"
            })
            .muted()
            .text_sm();
            if ui.switch(&mut a.actions_enabled, "").changed() && !a.actions_enabled {
                ui.request_repaint();
            }
        });
        ui.separator();
        ui.row()
            .w_fill()
            .px(16)
            .py(14)
            .gap(20)
            .items_start()
            .children(|ui| {
                ui.column().w_fill().gap(8).children(|ui| {
                    ui.text("默认 AI 模型").font_semibold();
                    let mut model = a.public_settings.default_ai.clone();
                    if ui.select(&mut model, &choices).w_fill().changed() {
                        a.apply_settings_update(
                            ui,
                            SettingsUpdate {
                                default_ai: Some(model),
                                ..Default::default()
                            },
                        );
                    }
                });
                ui.column().w_fill().gap(6).children(|ui| {
                    ui.text("快捷提问快捷键").font_semibold();
                    shortcut(ui, a);
                    ui.text("全局唤起快捷提问窗口").text_sm().muted();
                });
            });
    });
    let track = cpui::Color::hex(if t.is_dark() { 0x232730 } else { 0xeceef2 });
    ui.row()
        .w_fill()
        .p(3)
        .gap(3)
        .rounded(10)
        .bg(track)
        .children(|ui| {
            for (page, title) in [
                (ActionPage::Actions, "划词动作"),
                (ActionPage::Result, "结果窗口"),
                (ActionPage::Filter, "应用过滤"),
            ] {
                let selected = a.settings_ui.page == page;
                let tab = ui.row().w_fill().justify_center().py(6).rounded(8);
                let tab = if selected {
                    tab.bg_surface().shadow_sm()
                } else {
                    tab.hover(|s| s.bg(p.hover_bg))
                };
                let (_, response) = tab.children_with_response(|ui| {
                    ui.text(title).font_medium().text_color(if selected {
                        t.accent
                    } else {
                        t.muted_foreground
                    });
                });
                if response.clicked() {
                    a.settings_ui.page = page;
                }
            }
        });
    ui.key(a.settings_ui.page, |ui| match a.settings_ui.page {
        ActionPage::Result => card(ui, |ui| result(ui, a)),
        ActionPage::Filter => card(ui, |ui| {
            ui.column()
                .w_fill()
                .p(18)
                .gap(12)
                .children(|ui| filter(ui, a))
        }),
        ActionPage::Actions => action_list(ui, a, choices),
    });
}
fn action_header(ui: &mut Ui<'_>, title: &str) {
    ui.row().w_fill().px(16).py(10).children(|ui| {
        ui.text(title).font_semibold();
    });
    ui.separator();
}
fn action_list(ui: &mut Ui<'_>, a: &mut PopperApp, mut choices: Vec<(DefaultAiModel, String)>) {
    let mut list = a.public_settings.actions.clone();
    let p = theme::palette(ui);
    let t = ui.theme();
    ui.column().w_fill().gap(8).children(|ui| {
        ui.text("桌面预览舞台").font_semibold();
        card(ui, |ui| {
            action_header(ui, "界面预览 (桌面悬浮动作条)");
            ui.stack()
                .w_fill()
                .justify_center()
                .items_center()
                .children(|ui| {
                    ui.canvas(cpui::Sizing::FILL, 96)
                        .pointer_events_none()
                        .paint(|canvas| {
                            let (w, h) = canvas.size();
                            let dot = t.foreground.alpha(0.13);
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
                    ui.flow()
                        .gap(6)
                        .px(14)
                        .py(8)
                        .bg_surface()
                        .bordered()
                        .rounded_full()
                        .shadow_md()
                        .children(|ui| {
                            theme::popper_icon(ui, 18.);
                            ui.text("Ask AI").font_medium();
                            ui.column().w(1).h(18).bg(t.border).children(|_| {});
                            for item in list
                                .iter()
                                .filter(|v| v.enabled && v.kind != ActionKind::Ask)
                                .take(MAX_ENABLED_ACTIONS)
                            {
                                ui.row()
                                    .gap(3)
                                    .p(4)
                                    .rounded_md()
                                    .hover(|s| s.bg(p.hover_bg))
                                    .children(|ui| {
                                        ui.icon(super::icons::action(&item.icon))
                                            .text_color(t.accent);
                                        ui.text(&item.name).text_sm();
                                    });
                            }
                        });
                });
        });
    });
    let mut changed = false;
    let mut committed = false;
    ui.column().w_fill().gap(8).children(|ui| {
        ui.text("动作列表").font_semibold();
        card(ui, |ui| {
            let add = ui.row().w_fill().px(16).py(10).gap(8).children(|ui| {
                ui.text("已启用的划词动作").font_semibold();
                ui.spacer();
                ui.text_input(&mut a.settings_ui.action_search)
                    .placeholder("搜索动作")
                    .w(150);
                ui.button("+ 新增动作").small().outline().clicked()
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
            let moved = ui.key(&query, |ui| {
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
                                    theme::icon_well(
                                        ui,
                                        super::icons::action(&item.icon),
                                        Accent,
                                        28.,
                                    );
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
                                        ui.open_dialog("action-editor");
                                    }
                                    if item.kind == ActionKind::Custom
                                        && ui
                                            .button("删除")
                                            .tooltip("删除")
                                            .icon(IconName::Trash)
                                            .icon_only()
                                            .small()
                                            .ghost()
                                            .clicked()
                                    {
                                        remove = Some(item.id.clone());
                                    }
                                    changed |= ui.switch(&mut item.enabled, "").changed();
                                });
                        });
                    })
            });
            for (slot, item) in slots.into_iter().zip(visible) {
                list[slot] = item;
            }
            ui.separator();
            let (_, add_custom) = ui
                .row()
                .w_fill()
                .px(16)
                .py(11)
                .gap(6)
                .hover(|s| s.bg(p.hover_bg))
                .children_with_response(|ui| {
                    ui.icon(IconName::Plus).size(16);
                    ui.text("添加自定义动作");
                });
            if add_custom.clicked() || add {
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
                    thinking_mode: ThinkingMode::Off,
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
    }
    if let Some(mut draft) = a.settings_ui.action.take() {
        choices[0].1 = "使用默认模型".into();
        ui.dialog("action-editor").title("编辑动作").children(|ui| {
            ui.column().w(440).gap(10).children(|ui| {
                action_form(ui, &mut draft, &choices);
                let save = ui.row().w_fill().gap(8).children(|ui| {
                    ui.spacer();
                    if ui.button("取消").clicked() {
                        ui.close_dialog("action-editor");
                    }
                    ui.button("保存动作").primary().clicked()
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
fn action_form(ui: &mut Ui<'_>, item: &mut ActionDefinition, choices: &[(DefaultAiModel, String)]) {
    ui.text("动作名称").font_medium();
    ui.text_input(&mut item.name)
        .placeholder("动作名称")
        .w_fill();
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
            if ui
                .button("")
                .icon(super::icons::action(icon))
                .disabled(item.icon == icon)
                .clicked()
            {
                item.icon = icon.into();
            }
        }
    });
    if item.kind == ActionKind::Ask {
        ui.text("提问固定使用默认模型，思考模式关闭");
    } else {
        ui.text("模型覆盖").font_medium();
        let mut model = DefaultAiModel {
            provider_id: item.provider_id.clone().unwrap_or_default(),
            model_id: item.model_id.clone().unwrap_or_default(),
        };
        if ui.select(&mut model, choices).w_fill().changed() {
            item.provider_id = (!model.provider_id.is_empty()).then_some(model.provider_id);
            item.model_id = (!model.model_id.is_empty()).then_some(model.model_id);
        }
        use ThinkingMode::*;
        ui.row().gap(6).children(|ui| {
            ui.text("思考模式");
            ui.select(
                &mut item.thinking_mode,
                &[
                    (Off, "关闭"),
                    (Minimal, "最少"),
                    (Low, "低"),
                    (Medium, "中"),
                    (High, "高"),
                    (Xhigh, "极高"),
                ],
            );
        });
    }
    ui.text("提示词必须包含 {text}，可用 {target_language} 和 {output_language}，保存时转为核心模板格式")
        .muted().text_sm().w_fill();
    ui.text_input(item.prompt.get_or_insert_with(String::new))
        .multiline(4)
        .w_fill();
}
