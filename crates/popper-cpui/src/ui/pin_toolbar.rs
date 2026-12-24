use super::{
    capture_bar::{self, tool_button},
    pin::{commands, copy, history, save},
};
use crate::capture::{scene, session::PinWindowState as Pin, surface};
use cpui::{IconName as I, Options, Rect, Ui};
use popper_core::capture::{
    CaptureRect,
    pins::toolbar::{Placement, WIDTH},
};

const HEIGHT: f32 = 40.;
const PALETTE_GAP: f32 = 4.;
const TOOLTIP_PAD: f32 = 34.;
pub fn options(a: &Pin) -> Options {
    let image = a.logical_bounds();
    Options::new("贴图工具条")
        .app_id(crate::desktop::ID)
        .transparent(true)
        .skip_taskbar(true)
        .decorations(false)
        .resizable(false)
        .size(WIDTH as f32, HEIGHT)
        .position(image.x, image.y + image.h + 8.)
        .always_on_top(a.always_on_top)
        .focused(false)
}
pub fn show(ui: &mut Ui, a: &mut Pin) {
    if ui.local_mut(
        "pin-toolbar-surface-configured",
        || false,
        |set| !std::mem::replace(set, true),
    ) {
        surface::configure_pin_surface(ui);
    }
    if !a.toolbar_visible {
        return;
    }
    if !ui.is_window_open(crate::app::window_pin(&a.id)) {
        a.hide_toolbar();
        ui.close_window();
        return;
    }
    if ui.input().pressed {
        a.commit_text();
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

    let visible = a.annotations_visible;
    if !visible {
        a.color_picker_open = false;
    }
    let selected = visible && a.selected_annotation.is_some();
    let bar_h = if a.color_picker_open {
        2. * HEIGHT + PALETTE_GAP
    } else {
        HEIGHT
    };
    let image = a.logical_bounds();
    let center = (image.x + image.w / 2., image.y + image.h / 2.);
    let monitor = ui
        .monitors()
        .iter()
        .find(|m| m.bounds.contains(center.0, center.1))
        .copied()
        .or_else(|| ui.window_monitor());
    let (x, y, width, bar_h) = if let Some(m) = monitor {
        let r = m.work_area;
        let scale = a.scale.max(1.) as f32;
        let work = CaptureRect {
            x: (r.x * scale).round() as i32,
            y: (r.y * scale).round() as i32,
            width: (r.w * scale).round() as u32,
            height: (r.h * scale).round() as u32,
        };
        let b = ui.local_mut("pin-placement", Placement::default, |placement| {
            placement.layout(a.bounds, work, bar_h.into(), scale.into())
        });
        (
            b.x as f32 / scale,
            b.y as f32 / scale,
            b.width as f32 / scale,
            b.height as f32 / scale,
        )
    } else {
        (image.x, image.y + image.h + 8., WIDTH as f32, bar_h)
    };
    let (prev_bar_y, mut last_shift) = ui.local_mut(
        "pin-toolbar-hover-state",
        || (0_f32, None::<std::time::Instant>),
        |state| *state,
    );
    let transitioning =
        last_shift.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(120));
    let hovering = ui.input().pointer.is_some_and(|(px, py)| {
        if transitioning {
            return true;
        }
        let sy = ui
            .window_position()
            .map_or(y + py - prev_bar_y, |(_, wy)| wy + py);
        px >= 0. && px <= width && sy >= y && sy <= y + bar_h
    });
    let (win_y, win_h, bar_y) = if !hovering {
        (y, bar_h, 0.)
    } else if monitor.is_none_or(|m| y + bar_h + TOOLTIP_PAD <= m.work_area.y + m.work_area.h) {
        (y, bar_h + TOOLTIP_PAD, 0.)
    } else {
        (y - TOOLTIP_PAD, bar_h + TOOLTIP_PAD, TOOLTIP_PAD)
    };
    if (bar_y - prev_bar_y).abs() > 0.5 {
        last_shift = Some(std::time::Instant::now());
    }
    ui.local_mut(
        "pin-toolbar-hover-state",
        || (0_f32, None::<std::time::Instant>),
        |state| *state = (bar_y, last_shift),
    );
    let (w, h) = ui.window_size();
    if (w - width).abs() >= 0.5 || (h - win_h).abs() >= 0.5 {
        ui.set_window_size(width, win_h);
    }
    if ui
        .window_position()
        .is_none_or(|(wx, wy)| (wx - x).abs() >= 0.5 || (wy - win_y).abs() >= 0.5)
    {
        ui.set_window_position(x, win_y);
    }

    // Reserve padding and divider, then fit 14 icons (including fixed Eye/EyeOff slot) and four compact controls.
    let icons = 14.;
    let mut theme = capture_bar::theme(&ui.theme());
    let available = width - 13.;
    let step = ((available - 4. * 27.) / icons).max(available / (icons + 4.));
    theme.control_height = step - 2.;
    let compact = step.min(27.);
    let area = Rect::new(4. + 7. * step + compact, bar_y + 5., 3. * compact - 2., 27.);
    ui.stack().size(width, win_h).children(|ui| {
        ui.with_theme(theme, |ui| {
            capture_bar::surface(ui, Rect::new(0., bar_y, width, HEIGHT), |ui| {
                for (tool, icon, name) in capture_bar::ANNOTATION_TOOLS {
                    if tool_button(ui, Some(icon), name, a.tool == tool, !visible, None, None) {
                        a.selected_annotation = None;
                        a.interaction.last_click = None;
                        a.tool = tool;
                    }
                }
                if tool_button(
                    ui,
                    None,
                    "标注颜色",
                    a.color_picker_open,
                    !visible,
                    Some(scene::to_cpui_color(scene::parse_hex_color(&a.color))),
                    None,
                ) {
                    a.color_picker_open = !a.color_picker_open;
                    ui.request_repaint();
                }
                capture_bar::line_width(ui, &mut a.line_width, !visible, area);
                let busy = a.interaction.text.is_some()
                    || a.interaction.draft.is_some()
                    || a.interaction.object_drag.is_some();
                let mut action = |icon, name, disabled| {
                    tool_button(
                        ui,
                        Some(icon),
                        name,
                        false,
                        !visible || busy || disabled,
                        None,
                        None,
                    )
                };
                if action(I::Undo, "撤销", !a.annotations.can_undo()) {
                    history(a, false)
                }
                if action(I::Redo, "重做", !a.annotations.can_redo()) {
                    history(a, true)
                }
                if action(I::Trash, "删除标注", !selected)
                    && let Some(id) = a.selected_annotation.take()
                {
                    a.annotations.delete_by_id(&id);
                    a.interaction.last_click = None;
                    ui.request_repaint();
                }
                capture_bar::divider(ui);
                if tool_button(
                    ui,
                    Some(if visible { I::Eye } else { I::EyeOff }),
                    if visible {
                        "隐藏标注"
                    } else {
                        "显示标注（当前已隐藏）"
                    },
                    !visible,
                    false,
                    None,
                    None,
                ) {
                    a.toggle_annotations_visible();
                    ui.request_repaint();
                }
                let saving =
                    tool_button(ui, Some(I::Download), "另存图像…", false, busy, None, None);
                let copying = capture_bar::primary_tool_button(ui, I::Copy, "复制图像", busy);
                let close = tool_button(ui, Some(I::Close), "隐藏工具条", false, busy, None, None);
                if saving {
                    save(ui)
                }
                if copying {
                    copy(ui, a)
                }
                if close {
                    a.hide_toolbar();
                }
            });
        });
        if a.color_picker_open && bar_h > HEIGHT {
            let mut theme = capture_bar::theme(&ui.theme());
            theme.control_height = theme.control_height.min((width - 102.) / 9.);
            ui.with_theme(theme, |ui| {
                capture_bar::surface(
                    ui,
                    Rect::new(0., bar_y + HEIGHT + PALETTE_GAP, width, HEIGHT),
                    |ui| {
                        if capture_bar::palette_contents(ui, &mut a.color, &mut a.color_hex_draft) {
                            a.color_picker_open = false;
                            ui.request_repaint();
                        }
                    },
                );
            });
        }
    });
}
