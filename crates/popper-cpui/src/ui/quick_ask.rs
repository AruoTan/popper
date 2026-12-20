use super::toolbar::{error_bar, notice};
use crate::theme::{self, PillTone};
use crate::{
    app::PopperApp,
    attachments::{SelectedAttachment, format_size, read_attachments_from_paths},
    platform,
};
use cpui::{FileDialog, IconName, Key, KeyCode, Ui};

const PICKER: &str = "quick-ask-attach";
#[derive(Default)]
pub struct QuickAskState {
    pub pending_placement: Option<platform::WindowPlacement>,
    pub question: String,
    pub file_dialog_open: bool,
    pub attachments: Vec<SelectedAttachment>,
    pub error: Option<String>,
}
impl QuickAskState {
    pub(crate) fn height(&self) -> i32 {
        236 + if self.attachments.is_empty() { 0 } else { 92 }
            + if self.error.is_some() { 42 } else { 0 }
    }
    fn cards(&mut self, ui: &mut Ui<'_>) {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text(format!("{} 个附件", self.attachments.len()))
                .muted()
                .text_sm();
            ui.spacer();
            if self.attachments.iter().any(|a| a.payload.kind != "text") {
                ui.text("需模型支持解析").text_sm().muted();
            }
        });
        let mut remove = None;
        let p = theme::palette(ui);
        let mut remove_theme = ui.theme();
        remove_theme.accent = remove_theme.muted_foreground;
        remove_theme.accent_hover = remove_theme.danger;
        ui.scroll().w_fill().h(68).children(|ui| {
            ui.flow().w_fill().gap(6).children(|ui| {
                for a in &self.attachments {
                    ui.row()
                        .bg(p.card_bg)
                        .hover(|s| s.border(1., p.accent_border).bg(p.hover_bg))
                        .bordered()
                        .rounded_md()
                        .px(6)
                        .py(3)
                        .gap(5)
                        .children(|ui| {
                            if let Some(bitmap) = &a.preview {
                                ui.image(bitmap).w(20).h(20);
                            } else {
                                theme::icon_well(
                                    ui,
                                    if a.payload.kind == "image" {
                                        IconName::Image
                                    } else {
                                        IconName::FileText
                                    },
                                    PillTone::Accent,
                                    24.,
                                );
                            }
                            ui.text(&a.payload.name)
                                .text_sm()
                                .w(120)
                                .truncate()
                                .tooltip(&a.payload.name);
                            ui.text(format_size(a.size)).text_sm().muted();
                            if ui
                                .row()
                                .rounded_sm()
                                .hover(|s| s.bg(remove_theme.danger.alpha(0.14)))
                                .children(|ui| {
                                    ui.with_theme(remove_theme, |ui| {
                                        ui.button("移除附件")
                                            .small()
                                            .icon_only()
                                            .link()
                                            .icon(IconName::Close)
                                            .tooltip("移除附件")
                                            .clicked()
                                    })
                                })
                            {
                                remove = Some(a.id.clone());
                            }
                        });
                }
            });
        });
        if let Some(id) = remove {
            self.attachments.retain(|a| a.id != id);
            self.error = None;
        }
    }
}

pub fn show(ui: &mut Ui<'_>, app: &mut PopperApp) {
    let p = theme::palette(ui);
    let accent = ui.theme().accent;
    let state = &mut app.quick_ask;
    if let Some(placement) = state.pending_placement.take() {
        if !platform::position_window_at(ui, placement) {
            state.pending_placement = Some(placement);
        }
    }
    let mut close = ui.take_key(Key::Escape);
    let mut settings = false;
    let mut paths = Vec::new();
    if let Some(outcome) = ui.file_dialog_outcome(PICKER) {
        if let cpui::FileDialogOutcome::Chosen(chosen) = outcome {
            paths.extend_from_slice(chosen);
        }
        if state.file_dialog_open {
            state.file_dialog_open = false;
            ui.set_always_on_top(true);
            ui.focus_window();
        }
    }
    paths.extend_from_slice(ui.dropped_files());
    if !paths.is_empty() {
        match read_attachments_from_paths(&state.attachments, &paths) {
            Ok(next) => {
                state.attachments = next;
                state.error = None;
            }
            Err(e) => state.error = Some(e),
        }
    }

    let input = ui.input();
    // Plain Enter and Ctrl/Cmd+Enter send. Leave Shift+Enter and IME composition to the editor.
    let mut send = input.preedit.is_empty()
        && !input.shift
        && !input
            .shortcuts
            .iter()
            .any(|s| s.key == KeyCode::Named(Key::Enter) && (s.mods.alt || s.mods.shift))
        && ui.take_key(Key::Enter);
    let shadow = ui.theme().shadow;
    ui.column().w_fill().h_fill().p(12).children(|ui| {
        ui.column()
            .w_fill()
            .h_fill()
            .bg_surface()
            .bordered()
            .rounded(16)
            .overflow_hidden()
            .shadow(10, 2, shadow)
            .px(16)
            .py(14)
            .gap(10)
            .children(|ui| {
                ui.row().w_fill().gap(8).drag_window().children(|ui| {
                    theme::popper_icon(ui, 22.);
                    ui.text("问 AI").font_semibold();
                    theme::pill(ui, "快捷提问", PillTone::Accent);
                    ui.spacer();
                    settings = ui
                        .row()
                        .rounded_sm()
                        .hover(|s| s.bg(p.hover_bg))
                        .active(|s| s.bg(p.active_bg))
                        .children(|ui| {
                            ui.button("设置")
                                .small()
                                .icon_only()
                                .ghost()
                                .icon(IconName::Settings)
                                .tooltip("设置")
                                .clicked()
                        });
                    close |= ui
                        .row()
                        .rounded_sm()
                        .hover(|s| s.bg(p.hover_bg))
                        .active(|s| s.bg(p.active_bg))
                        .children(|ui| {
                            ui.button("关闭")
                                .small()
                                .icon_only()
                                .ghost()
                                .icon(IconName::Close)
                                .tooltip("关闭")
                                .clicked()
                        });
                });

                if !state.attachments.is_empty() {
                    ui.column().w_fill().gap(0).children(|ui| state.cards(ui));
                }
                let (input, frame) = ui
                    .column()
                    .w_fill()
                    .h_fill()
                    .bg(p.inset_bg)
                    .bordered()
                    .rounded_md()
                    .p(8)
                    .focus_within(|s| s.border(1.5, accent))
                    .children_with_response(|ui| {
                        theme::blinking_caret(ui, "quick-ask-input", |ui| {
                            ui.textarea(&mut state.question)
                                .unframed()
                                .autofocus()
                                .placeholder("有什么想问的？")
                                .w_fill()
                                .h_fill()
                                .response()
                        })
                    });
                theme::focus_input(ui, &frame, &input);
                if let Some(e) = &state.error {
                    settings |= error_bar(ui, e, "去设置", 32);
                }
                let enabled = !state.question.trim().is_empty() || !state.attachments.is_empty();
                ui.row().w_fill().gap(8).children(|ui| {
                    if ui
                        .button("添加附件")
                        .small()
                        .ghost()
                        .icon(IconName::Paperclip)
                        .tooltip("图片、文档或其他文件 · 每个最多 8 MB，合计最多 20 MB")
                        .clicked()
                        && !state.file_dialog_open
                    {
                        state.file_dialog_open = true;
                        ui.set_always_on_top(false);
                        ui.show_file_dialog(PICKER, FileDialog::open_files().title("选择附件"));
                    }

                    ui.spacer();
                    ui.text("Enter 发送 · Shift + Enter 换行").text_sm().muted();
                    send |= ui
                        .button("发送")
                        .icon(IconName::Send)
                        .icon_only()
                        .tooltip("发送")
                        .small()
                        .primary()
                        .disabled(!enabled)
                        .clicked();
                    send &= enabled;
                });
            });
    });
    if close {
        ui.close_window();
        return;
    }
    if (ui.window_size().1 - state.height() as f32).abs() > 1.0 {
        ui.set_window_size(560, state.height());
    }
    if settings {
        let guidance = state.error.as_deref().and_then(notice);
        app.open_settings_with_guidance(ui, Some("providers"), guidance);
    } else if send {
        let question = state.question.clone();
        let attachments = state
            .attachments
            .iter()
            .map(|a| a.payload.clone())
            .collect();
        let origin = platform::window_center(ui).or_else(platform::current_cursor_position);
        match app.launch_quick_ask(ui, question, attachments, origin) {
            Ok(_) => {
                app.quick_ask = Default::default();
                ui.close_window();
            }
            Err(e) => {
                app.quick_ask.error = Some(e);
                ui.request_repaint();
            }
        }
    }
}
