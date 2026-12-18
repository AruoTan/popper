use super::icons;
use crate::{app::PopperApp, platform, theme};
use cpui::{IconName, Ui};
use cpui_icon::prelude::*;
use popper_core::{
    models::{ActionDefinition, ActionKind, MAX_ENABLED_ACTIONS, Point, PublicSettings},
    selection::SelectionPayload,
};

#[derive(Default)]
pub struct ToolbarState {
    pub selection: Option<SelectionPayload>,
    pub ask_expanded: bool,
    pub ask_question: String,
    pub error: Option<String>,
}
fn actions(settings: &PublicSettings) -> Vec<&ActionDefinition> {
    let mut list: Vec<_> = settings
        .actions
        .iter()
        .filter(|a| a.enabled && a.kind != ActionKind::Ask)
        .collect();
    list.sort_by_key(|a| a.order);
    list.truncate(MAX_ENABLED_ACTIONS);
    list
}
fn label(name: &str) -> String {
    if name.chars().count() > 6 {
        format!("{}…", name.chars().take(5).collect::<String>())
    } else {
        name.to_owned()
    }
}
impl ToolbarState {
    pub fn new(payload: SelectionPayload) -> Self {
        Self {
            selection: Some(payload),
            ..Self::default()
        }
    }
    fn position(&self) -> Option<(f32, f32)> {
        let p = self.selection.as_ref()?;
        let m = &p.mouse.current;
        let (x, y) = p
            .bounds
            .as_ref()
            .map(|b| (b.x, b.y + b.height))
            .unwrap_or((m.x, m.y));
        (x.is_finite() && y.is_finite() && (x != 0. || y != 0.))
            .then_some((x as f32, y as f32 + 10.))
    }
    pub(crate) fn size(&self, settings: &PublicSettings) -> (i32, i32) {
        let (width, height) = if self.ask_expanded {
            (462, 102)
        } else {
            let width = 52
                + actions(settings)
                    .iter()
                    .map(|a| {
                        35 + label(&a.name)
                            .chars()
                            .map(|c| if c.is_ascii() { 8 } else { 12 })
                            .sum::<i32>()
                    })
                    .sum::<i32>();
            (
                if self.error.is_some() {
                    width.max(280)
                } else {
                    width
                },
                48,
            )
        };
        (width, height + if self.error.is_some() { 46 } else { 0 })
    }
    pub fn options(&self, settings: &PublicSettings) -> cpui::Options {
        let (w, h) = self.size(settings);
        let opts = platform::window_options("划词工具栏", true).size(w, h);
        if let Some((x, y)) = self.position() {
            opts.position(x, y)
        } else {
            opts.centered()
        }
    }
}
pub(crate) fn notice(e: &str) -> Option<String> {
    let messages = [
        "请先为动作选择 AI 服务商",
        "请先为动作选择模型",
        "选择的服务商不存在",
        "选择的模型不存在或已被删除",
        "选择的模型不存在，请重新选择",
        "请先在动作设置中选择默认模型",
        "请先选择默认模型或为动作指定模型",
        "找不到服务商",
        "请先为服务商保存 API Key",
        "无法读取本地加密的 API Key",
    ];
    if !messages.iter().any(|m| e.contains(m)) {
        return None;
    }
    Some(
        if e.contains("API Key") {
            "请先为服务商保存 API Key，再为工具栏动作选择模型。"
        } else if e.contains("服务商不存在") {
            "所选服务商不可用，请重新配置 AI 服务商与模型。"
        } else if e.contains("模型不存在") {
            "所选模型不可用，请重新为工具栏动作选择模型。"
        } else {
            "请先配置 AI 服务商与模型，再为工具栏动作选择模型。"
        }
        .into(),
    )
}
pub(super) fn error_bar(ui: &mut Ui<'_>, error: &str, label: &str, height: i32) -> bool {
    let mut settings = false;
    let danger = ui.theme().danger;
    ui.row()
        .w_fill()
        .h(height)
        .px(8)
        .gap(6)
        .rounded_md()
        .bg(danger.alpha(0.14))
        .children(|ui| {
            ui.icon(IconName::Warning);
            ui.text(error).text_sm().w_fill().truncate().tooltip(error);
            if notice(error).is_some() {
                settings = ui.button(label).small().ghost().clicked();
            }
        });
    settings
}
pub fn show(ui: &mut Ui<'_>, app: &mut PopperApp) {
    let colors = theme::palette(ui);
    let t = ui.theme();
    let state = &mut app.toolbar;
    let Some(p) = &state.selection else { return };
    let cursor = Point {
        x: p.mouse.current.x.round() as i32,
        y: p.mouse.current.y.round() as i32,
    };
    let mut action = None;
    let mut submit = false;
    let mut close = false;
    let mut settings = false;
    ui.column().w_fill().h_fill().p(6).gap(6).children(|ui| {
        if state.ask_expanded {
            ui.column()
                .w(450)
                .bg_surface()
                .bordered()
                .rounded_lg()
                .shadow_md()
                .gap(0)
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .bg(colors.header_bg)
                        .rounded_md()
                        .px(12)
                        .py(6)
                        .gap(8)
                        .children(|ui| {
                            ui.lucide(Lucide::Quote).size(14).color(t.muted_foreground);
                            ui.text(p.text.replace(['\r', '\n'], " "))
                                .muted()
                                .text_sm()
                                .w_fill()
                                .truncate()
                                .tooltip(&p.text);
                            close = ui
                                .row()
                                .rounded_sm()
                                .hover(|s| s.bg(colors.hover_bg))
                                .children(|ui| {
                                    ui.button("关闭")
                                        .icon(IconName::Close)
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .tooltip("关闭")
                                        .clicked()
                                });
                        });
                    ui.separator();
                    ui.column().w_fill().p(6).children(|ui| {
                        ui.row()
                            .w_fill()
                            .px(8)
                            .py(8)
                            .gap(8)
                            .bg(colors.inset_bg)
                            .bordered()
                            .rounded_md()
                            .focus_within(|s| s.border(1.5, t.accent))
                            .children(|ui| {
                                theme::popper_icon(ui, 18.);
                                submit = ui
                                    .text_input(&mut state.ask_question)
                                    .placeholder("向 AI 询问上述内容")
                                    .unframed()
                                    .autofocus()
                                    .w_fill()
                                    .submitted();
                                submit |= ui
                                    .button("发送")
                                    .primary()
                                    .icon(IconName::Send)
                                    .icon_only()
                                    .small()
                                    .disabled(state.ask_question.trim().is_empty())
                                    .tooltip("发送")
                                    .clicked();
                            });
                    });
                });
        } else {
            ui.row()
                .bg_surface()
                .bordered()
                .rounded(12)
                .shadow_md()
                .px(6)
                .py(4)
                .gap(2)
                .children(|ui| {
                    let (_, ask) = ui
                        .row()
                        .size(24, 24)
                        .center()
                        .rounded_sm()
                        .hover(|s| s.bg(colors.accent_soft))
                        .active(|s| s.bg(colors.active_bg))
                        .children_with_response(|ui| theme::popper_icon(ui, 18.));
                    ui.tooltip(&ask, "问 AI");
                    if ask.clicked() {
                        state.ask_expanded = true;
                        state.error = None;
                        ui.focus_window();
                        ui.request_repaint();
                    }
                    let actions = actions(&app.public_settings);
                    if !actions.is_empty() {
                        ui.column().w(1).h(18).bg(t.border).children(|_| {});
                    }
                    for a in actions {
                        if ui
                            .row()
                            .rounded_sm()
                            .hover(|s| s.bg(colors.hover_bg))
                            .active(|s| s.bg(colors.active_bg))
                            .children(|ui| {
                                ui.button(label(&a.name))
                                    .ghost()
                                    .small()
                                    .icon(icons::action(&a.icon))
                                    .tooltip(&a.name)
                                    .clicked()
                            })
                        {
                            action = Some(a.id.clone());
                        }
                    }
                });
        }
        if let Some(e) = &state.error {
            settings = error_bar(ui, e, "打开设置", 40);
        }
    });
    if close {
        state.ask_expanded = false;
        ui.close_window();
        return;
    }
    let (w, h) = state.size(&app.public_settings);
    if ui.window_size() != (w as f32, h as f32) {
        ui.set_window_size(w, h);
    }
    let result = if let Some(id) = action {
        let text = p.text.clone();
        app.launch_action(ui, &id, text, Some(cursor), None)
    } else if submit && !state.ask_question.trim().is_empty() {
        let text = p.text.clone();
        let q = state.ask_question.clone();
        app.launch_ask_with_selection(ui, text, q, Some(cursor))
    } else if settings {
        let guidance = state.error.as_deref().and_then(notice);
        app.open_settings_with_guidance(ui, Some("providers"), guidance);
        ui.close_window();
        return;
    } else {
        return;
    };
    match result {
        Ok(_) => ui.close_window(),
        Err(e) => {
            app.toolbar.error = Some(e);
            ui.request_repaint();
        }
    }
}
