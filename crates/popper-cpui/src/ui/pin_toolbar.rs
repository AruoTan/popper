use super::pin::{commands, copy, history, save};
use crate::capture::{scene, session::PinWindowState as Pin};
use cpui::{IconName, Options, Ui};
use popper_core::capture::CaptureTool::*;
const WIDTH: f32 = 824.;
const HEIGHT: f32 = 42.;
fn position(a: &Pin) -> (f32, f32) {
    let r = a.bounds;
    (
        r.x as f32 + (r.width as f32 - WIDTH) / 2.,
        r.y as f32 + r.height as f32 + 6.,
    )
}
pub fn options(a: &Pin) -> Options {
    let (x, y) = position(a);
    Options::new("贴图工具条")
        .app_id(crate::desktop::ID)
        .decorations(false)
        .resizable(false)
        .size(WIDTH, HEIGHT)
        .position(x, y)
        .always_on_top(a.always_on_top)
        .focused(false)
}
pub fn show(ui: &mut Ui, a: &mut Pin) {
    if !a.toolbar_visible {
        return;
    }
    if !ui.is_window_open(crate::app::window_pin(&a.id)) {
        a.hide_toolbar();
        ui.close_window();
        return;
    }
    commands(ui, a, true);
    let previous = ui.local_mut(
        "pin-level",
        || a.always_on_top,
        |level| std::mem::replace(level, a.always_on_top),
    );
    if previous != a.always_on_top {
        ui.set_always_on_top(a.always_on_top);
    }

    let (mut x, mut y) = position(a);
    let center = (x + WIDTH / 2., y - 6. - a.bounds.height as f32 / 2.);
    if let Some(m) = ui
        .monitors()
        .iter()
        .find(|m| m.bounds.contains(center.0, center.1))
        .copied()
        .or_else(|| ui.window_monitor())
    {
        let r = m.work_area;
        x = x.clamp(r.x, (r.x + r.w - WIDTH).max(r.x));
        if y + HEIGHT > r.y + r.h {
            y = a.bounds.y as f32 - HEIGHT - 6.;
        }
        y = y.clamp(r.y, (r.y + r.h - HEIGHT).max(r.y));
    }
    if ui.window_position() != Some((x.round(), y.round())) {
        ui.set_window_position(x.round(), y.round());
    }
    ui.row().p(5).gap(2).bg_surface().children(|ui| {
        for (tool, icon, name) in [
            (Select, IconName::Move, "选择"),
            (Rectangle, IconName::WindowMaximize, "矩形"),
            (Ellipse, IconName::Circle, "椭圆"),
            (Arrow, IconName::ArrowUpRight, "箭头"),
            (Pen, IconName::Brush, "画笔"),
            (Text, IconName::Type, "文字"),
            (Mosaic, IconName::Modules, "马赛克"),
        ] {
            let button = ui
                .button(name)
                .icon(icon)
                .icon_only()
                .small()
                .w(30.)
                .tooltip(name);
            if (if a.tool == tool {
                button.primary()
            } else {
                button.ghost()
            })
            .clicked()
            {
                a.tool = tool;
            }
        }
        for (redo, icon, label, disabled) in [
            (false, IconName::Undo, "撤销", a.annotations.is_empty()),
            (true, IconName::Redo, "重做", a.redo_stack.is_empty()),
        ] {
            if ui
                .button(label)
                .small()
                .icon(icon)
                .icon_only()
                .ghost()
                .w(30.)
                .tooltip(label)
                .disabled(disabled)
                .clicked()
            {
                history(a, redo)
            }
        }
        for hex in [
            "#ff4545", "#ff9f0a", "#ffd60a", "#30d158", "#0a84ff", "#bf5af2", "#ffffff", "#111111",
        ] {
            let fill = scene::to_cpui_color(scene::parse_hex_color(hex));
            let selected = a.color.eq_ignore_ascii_case(hex);
            ui.row()
                .w(24.)
                .rounded(6)
                .bordered()
                .bg(fill)
                .children(|ui| {
                    if ui
                        .button(if selected { "✓" } else { "" })
                        .small()
                        .ghost()
                        .w(24.)
                        .tooltip(hex)
                        .clicked()
                    {
                        a.color = hex.into()
                    }
                });
        }
        for width in [2, 4, 6, 8] {
            let button = ui
                .button(width)
                .small()
                .w(24.)
                .tooltip(format!("线宽 {width} px"));
            if (if a.line_width == width {
                button.primary()
            } else {
                button.ghost()
            })
            .clicked()
            {
                a.line_width = width;
            }
        }
        if ui
            .button(if a.annotations_visible {
                "隐藏"
            } else {
                "显示"
            })
            .small()
            .tooltip("标注显隐")
            .clicked()
        {
            a.annotations_visible = !a.annotations_visible;
        }
        if ui.button("复制").small().clicked() {
            copy(a)
        }
        if ui.button("保存").small().clicked() {
            save(ui)
        }
        if ui.button("关闭").small().clicked() {
            a.hide_toolbar();
        }
    });
}
