use crate::capture::{
    annotations::{self, TextDraft},
    scene,
};
use cpui::{Color, IconName, Key, Rect, Ui};
use popper_core::capture::CaptureTool::{self, *};

pub const PRESET_COLORS: [&str; 8] = [
    "#ff4545", "#ff9f0a", "#ffd60a", "#30d158", "#0a84ff", "#bf5af2", "#ffffff", "#111111",
];
pub const ANNOTATION_TOOLS: [(CaptureTool, IconName, &str); 7] = [
    (Select, IconName::Navigation, "选择与调整"),
    (Rectangle, IconName::WindowMaximize, "矩形"),
    (Ellipse, IconName::Circle, "椭圆"),
    (Arrow, IconName::ArrowUpRight, "箭头"),
    (Pen, IconName::Edit, "画笔"),
    (Text, IconName::Type, "文字"),
    (Mosaic, IconName::Modules, "马赛克"),
];

pub fn theme() -> cpui::Theme {
    let mut theme = cpui::Theme::light();
    theme.foreground = Color::hex(0x171717);
    theme.muted = Color::hex(0xdceaf8);
    theme.control_height = 27.;
    theme.font_size = 14.;
    theme.spacing = 1.;
    theme.radius = 3.;
    theme
}

pub fn surface(ui: &mut Ui, r: Rect, content: impl FnOnce(&mut Ui)) {
    ui.row()
        .offset(r.x, r.y)
        .size(r.w, r.h)
        .items_center()
        .p(4)
        .gap(2)
        .bg(Color::hex(0xf4f4f4).alpha(0.98))
        .border(1, Color::hex(0xb9b9b9))
        .rounded(6)
        .children_with_response(content);
}
pub fn tool_button(
    ui: &mut Ui,
    icon: Option<IconName>,
    name: &str,
    active: bool,
    disabled: bool,
    fill: Option<Color>,
    number: Option<u8>,
) -> bool {
    let compact = icon.is_none() || matches!(icon, Some(IconName::Minus | IconName::Plus));
    let mut t = ui.theme();
    if compact {
        t.control_height = t.control_height.min(25.);
        t.font_size = 12.;
    }
    let size = t.control_height;
    let blue = Color::hex(0xadcbea);
    let mut row = ui.row().size(size, size).rounded(3);
    if let Some(c) = fill {
        row = row.bg(c).border(1, Color::hex(0xc5c5c5));
        t.muted = c.alpha(0.);
    } else if active {
        row = row.bg(t.muted);
    }
    if active {
        row = row.border(1, blue);
    }
    if !disabled {
        row = row.hover(|s| s.border(1, blue));
    }
    row.children(|ui| {
        ui.with_theme(t, |ui| {
            let label = number.map(|n| n.to_string()).unwrap_or_default();
            let b = ui
                .button(label)
                .ghost()
                .w(size)
                .disabled(disabled)
                .tooltip(name);
            let response = if let Some(icon) = icon {
                b.icon(icon).icon_only().response()
            } else {
                b.response()
            };
            if response.hovered() && !disabled {
                ui.set_cursor(cpui::CursorIcon::Pointer);
            }
            response.clicked()
        })
    })
}

pub enum OutputAction {
    Save,
    Pin,
    Ask,
    Copy,
}

pub fn output_toolbar(ui: &mut Ui, rect: Rect, disabled: bool) -> Option<OutputAction> {
    let mut action = None;
    surface(ui, rect, |ui| {
        for (icon, label, choice) in [
            (IconName::Download, "保存", OutputAction::Save),
            (IconName::Pin, "贴图", OutputAction::Pin),
            (IconName::MessageSquare, "问 AI", OutputAction::Ask),
            (IconName::Copy, "复制", OutputAction::Copy),
        ] {
            if labeled_tool_button(ui, icon, label, "", false, disabled) {
                action = Some(choice);
            }
        }
    });
    action
}

pub fn labeled_tool_button(
    ui: &mut Ui,
    icon: IconName,
    label: &str,
    tooltip: &str,
    active: bool,
    disabled: bool,
) -> bool {
    let mut t = theme();
    t.font_size = 12.;
    t.spacing = 3.5;
    t.disabled_opacity = 0.35;
    let blue = Color::hex(0xadcbea);
    let mut row = ui.row().w_fill().h(27).rounded(3);
    if active {
        row = row.bg(t.muted).border(1, blue);
    }
    if !disabled {
        row = row.hover(|s| s.bg(t.muted).border(1, blue));
    }
    row.children(|ui| {
        ui.with_theme(t, |ui| {
            let mut button = ui
                .button(label)
                .icon(icon)
                .ghost()
                .w_fill()
                .disabled(disabled);
            if !tooltip.is_empty() {
                button = button.tooltip(tooltip);
            }
            let response = button.response();
            if response.hovered() && !disabled {
                ui.set_cursor(cpui::CursorIcon::Pointer);
            }
            response.clicked()
        })
    })
}

pub fn divider(ui: &mut Ui) {
    ui.row()
        .size(1, 22)
        .mx(2)
        .bg(Color::hex(0xc5c5c5))
        .children(|_| {});
}

pub fn normalize_hex_color(input: &str) -> Option<String> {
    let input = input.trim();
    let hex = input.strip_prefix('#').unwrap_or(input);
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| format!("#{}", hex.to_ascii_lowercase()))
}

pub fn palette_contents(ui: &mut Ui, color: &mut String, hex_draft: &mut String) -> bool {
    let mut applied = false;
    for hex in PRESET_COLORS {
        let c = scene::to_cpui_color(scene::parse_hex_color(hex));
        if tool_button(
            ui,
            None,
            hex,
            color.eq_ignore_ascii_case(hex),
            false,
            Some(c),
            None,
        ) {
            *color = hex.into();
            *hex_draft = hex.into();
            applied = true;
        }
    }
    let enter = ui
        .text_input(hex_draft)
        .placeholder("#1677ff")
        .max_length(7)
        .w(76.)
        .response()
        .submitted();
    let value = normalize_hex_color(hex_draft);
    let confirm = tool_button(
        ui,
        Some(IconName::Check),
        "应用自定义颜色",
        false,
        value.is_none(),
        None,
        None,
    );
    if (enter || confirm)
        && let Some(hex) = value
    {
        hex_draft.clone_from(&hex);
        *color = hex;
        applied = true;
    }
    applied
}

pub fn line_width(ui: &mut Ui, width: &mut u8, disabled: bool, area: Rect) {
    let input = ui.input();
    if !disabled && input.scroll != 0. && input.pointer.is_some_and(|(x, y)| area.contains(x, y)) {
        *width = (*width as i32 - input.scroll.signum() as i32).clamp(1, 32) as u8;
        ui.request_repaint();
    }
    if tool_button(
        ui,
        Some(IconName::Minus),
        "减小线宽",
        false,
        disabled || *width <= 1,
        None,
        None,
    ) {
        *width -= 1
    }
    tool_button(ui, None, "线宽", false, disabled, None, Some(*width));
    if tool_button(
        ui,
        Some(IconName::Plus),
        "增大线宽",
        false,
        disabled || *width >= 32,
        None,
        None,
    ) {
        *width += 1
    }
}

pub fn text_editor(ui: &mut Ui, draft: &mut TextDraft, rect: Rect, already_open: bool) -> bool {
    let mut submit = annotations::is_text_submit_shortcut(ui.input());
    if submit {
        ui.take_key(Key::Enter);
    }
    submit |= already_open
        && ui.input().pressed
        && ui
            .input()
            .pointer
            .is_some_and(|(px, py)| !rect.contains(px, py));
    let mut theme = cpui::Theme::dark();
    theme.surface = Color::hex(0x171b25);
    theme.background = Color::hex(0x111827);
    theme.accent = Color::hex(0x3e6ed3);
    ui.with_theme(theme, |ui| {
        ui.column()
            .offset(rect.x, rect.y)
            .size(rect.w, rect.h)
            .p(10)
            .gap(8)
            .rounded(8)
            .border(1., Color::hex(0xffffff).alpha(0.25))
            .bg(Color::hex(0x171b25).alpha(0.96))
            .children(|ui| {
                let mut input_theme = ui.theme();
                input_theme.foreground = scene::to_cpui_color(scene::parse_hex_color(&draft.color));
                let response = ui.with_theme(input_theme, |ui| {
                    ui.text_input(&mut draft.text)
                        .multiline(4)
                        .h((rect.h - 60.).max(1.))
                        .max_length(4000)
                        .autofocus()
                        .w_fill()
                        .response()
                });
                ui.focus(&response);
                submit |= ui
                    .button("完成文字")
                    .icon(IconName::Check)
                    .primary()
                    .clicked();
            })
    });
    submit
}
