use crate::capture::{
    annotations::{self, TextDraft, hit_annotation, translate_annotation},
    save_rgba_to_path, scene,
    session::PinWindowState as Pin,
    surface,
};
use cpui::{Color, CursorIcon, FileDialog, FileDialogOutcome, IconName, Key, Rect, Shortcut, Ui};
use popper_core::capture::{AnnotationPoint, AnnotationTool, CaptureAnnotation, CaptureTool};
use std::time::{Duration, Instant};

pub const SHADOW_PAD: f32 = 16.;
const SAVE: &str = "pin-png";

fn output(pin: &mut Pin) -> Result<std::borrow::Cow<'_, image::RgbaImage>, String> {
    pin.commit_text();
    if pin.annotations_visible && !pin.annotations.is_empty() {
        scene::render_scene_rgba(&pin.rgba, &pin.annotations.items).map(std::borrow::Cow::Owned)
    } else {
        Ok(std::borrow::Cow::Borrowed(&pin.rgba))
    }
}

fn feedback(
    pin: &mut Pin,
    result: Result<(), String>,
    label: impl Into<std::borrow::Cow<'static, str>>,
) {
    pin.error = result.err();
    pin.interaction.notice = pin.error.is_none().then(|| (label.into(), Instant::now()));
}

fn hud_notice(pin: &mut Pin, label: String) {
    pin.interaction.notice = Some((std::borrow::Cow::Owned(label), Instant::now()));
}

pub(super) fn copy(ui: &Ui<'_>, pin: &mut Pin) {
    let result = output(pin).and_then(|image| surface::copy_rgba_to_clipboard_for(ui, &image));
    feedback(pin, result, "已复制");
}

pub(super) fn save(ui: &mut Ui) {
    ui.show_file_dialog(
        SAVE,
        FileDialog::save_file()
            .title("保存贴图")
            .file_name("Popper-pin.png")
            .filter("PNG 图片", &["png"]),
    );
}

pub(super) fn commands(ui: &mut Ui, pin: &mut Pin, toolbar: bool) {
    if let Some(outcome) = ui.file_dialog_outcome(SAVE) {
        let result = match outcome {
            FileDialogOutcome::Chosen(paths) => paths
                .first()
                .ok_or_else(|| "未选择文件".to_string())
                .and_then(|path| save_rgba_to_path(output(pin)?.as_ref(), path)),
            FileDialogOutcome::Cancelled => return,
            _ => Err("无法打开保存对话框".into()),
        };
        feedback(pin, result, "已保存");
        ui.waker().wake();
    }
    if pin.color_picker_open {
        if ui.input().preedit.is_empty() && ui.take_key(Key::Escape) {
            pin.color_picker_open = false;
        }
        return;
    }
    let can_export = (pin.interaction.text.is_none() || toolbar)
        && pin.interaction.draft.is_none()
        && pin.interaction.object_drag.is_none();
    let destroy = pin.interaction.text.is_none()
        && ui.input().preedit.is_empty()
        && (ui.shortcut_pressed(Shortcut::new(Key::Escape).shift())
            || ui.shortcut_pressed(Shortcut::command('w').shift()));
    if destroy {
        ui.take_key(Key::Escape);
        let now = Instant::now();
        let confirmed = ui.local_mut("pin-shortcut-destroy-at", || None::<Instant>, |at| {
            let hit = at.is_some_and(|prev| now.duration_since(prev) <= Duration::from_secs(3));
            *at = if hit { None } else { Some(now) };
            hit
        });
        if confirmed {
            pin.interaction.destroy = true;
            pin.interaction.closing = true;
        } else {
            hud_notice(pin, "再按一次彻底销毁贴图".into());
        }
        ui.request_repaint();
    } else if pin.interaction.text.is_none() && ui.shortcut_pressed(Shortcut::command('w')) {
        pin.interaction.destroy = false;
        pin.interaction.closing = true;
        ui.request_repaint();
    } else if can_export && ui.shortcut_pressed(Shortcut::command('c')) {
        copy(ui, pin);
        ui.request_repaint();
    } else if can_export && ui.shortcut_pressed(Shortcut::command('s')) {
        save(ui);
    } else if ui.input().preedit.is_empty() && ui.take_key(Key::Escape) {
        if pin.interaction.menu.take().is_some() {
            ui.local_mut("pin-confirm-destroy", || false, |c| *c = false);
        } else if pin.interaction.text.take().is_none() && pin.selected_annotation.take().is_none()
        {
            if pin.toolbar_visible {
                pin.hide_toolbar();
            } else if !toolbar {
                pin.interaction.destroy = false;
                pin.interaction.closing = true;
            }
        }
        ui.request_repaint();
    }
    if pin.toolbar_visible
        && pin.annotations_visible
        && pin.interaction.text.is_none()
        && pin.interaction.draft.is_none()
        && pin.interaction.object_drag.is_none()
    {
        if (ui.take_key(Key::Delete) || ui.take_key(Key::Backspace))
            && let Some(id) = pin.selected_annotation.take()
        {
            pin.annotations.delete_by_id(&id);
            pin.interaction.last_click = None;
        }
        if ui.take_key(Key::Undo) || ui.shortcut_pressed(Shortcut::command('z')) {
            history(pin, false)
        }
        if ui.take_key(Key::Redo)
            || ui.shortcut_pressed(Shortcut::command('y'))
            || ui.shortcut_pressed(Shortcut::command('z').shift())
        {
            history(pin, true)
        }
    }
}
pub(super) fn history(a: &mut Pin, redo: bool) {
    if a.interaction.text.is_some()
        || a.interaction.draft.is_some()
        || a.interaction.object_drag.is_some()
    {
        return;
    }
    if redo {
        a.annotations.redo();
    } else {
        a.annotations.undo();
    }
    a.selected_annotation = None;
    a.interaction.last_click = None;
}

fn item(pin: &Pin, tool: AnnotationTool, start: AnnotationPoint) -> CaptureAnnotation {
    CaptureAnnotation {
        id: uuid::Uuid::new_v4().to_string(),
        tool,
        points: vec![start],
        color: pin.color.clone(),
        width: pin.line_width.into(),
        text: None,
    }
}
fn commit(pin: &mut Pin, annotation: CaptureAnnotation) {
    pin.annotations.push(annotation);
}
fn editor(ui: &mut Ui, pin: &mut Pin, img_w: f32, img_h: f32, scale: f32, already_open: bool) {
    let Some(draft) = &mut pin.interaction.text else {
        return;
    };
    let ew = (img_w - 8.).clamp(160., 310.).min(img_w.max(1.));
    let eh = (img_h - 8.).clamp(96., 152.).min(img_h.max(1.));
    let x = SHADOW_PAD + (draft.point.x as f32 * scale).clamp(0., img_w - ew);
    let y = SHADOW_PAD + (draft.point.y as f32 * scale).clamp(0., img_h - eh);
    let submit = super::capture_bar::text_editor(ui, draft, Rect::new(x, y, ew, eh), already_open);
    if submit {
        pin.commit_text();
        ui.request_repaint();
    }
}
fn menu_divider(ui: &mut Ui) {
    ui.row()
        .w_fill()
        .h(1)
        .my(4)
        .mx(6)
        .bg(Color::hex(0x111827).alpha(0.08))
        .children(|_| {});
}

fn menu_item(
    ui: &mut Ui,
    icon: IconName,
    label: &str,
    shortcut: Option<&str>,
    checked: Option<bool>,
    danger: bool,
    show_shortcut: bool,
) -> bool {
    let active = checked == Some(true);
    let accent = Color::hex(0x2563eb);
    let danger_color = Color::hex(0xdc2626);
    let icon_color = if danger {
        danger_color
    } else if active {
        accent
    } else {
        Color::hex(0x4b5563)
    };
    let text_color = if danger {
        danger_color
    } else {
        Color::hex(0x17191d)
    };
    let hover_bg = if danger {
        danger_color.alpha(0.10)
    } else {
        accent.alpha(0.09)
    };
    let (_, response) = ui
        .row()
        .w_fill()
        .h(28)
        .px(8)
        .rounded(6)
        .items_center()
        .justify_between()
        .gap(8)
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui.row().items_center().gap(8).children(|ui| {
                ui.icon(icon).size(14).text_color(icon_color);
                ui.text(label)
                    .text_size(12.5)
                    .font_medium()
                    .text_color(text_color);
            });
            if active {
                ui.icon(IconName::Check).size(13).text_color(accent);
            } else if show_shortcut && let Some(keys) = shortcut {
                ui.text(keys).text_size(12).text_color(Color::hex(0x525866));
            }
        });
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response.clicked()
}

fn menu(ui: &mut Ui, pin: &mut Pin, (x, y): (f32, f32), w: f32, h: f32) {
    let margin = 4.;
    let max_w = (w - 2. * margin).max(1.);
    let max_h = (h - 2. * margin).max(1.);
    let mw = 204_f32.min(max_w);
    let mh = 232_f32.min(max_h);
    let r = Rect::new(
        x.clamp(margin, (w - mw - margin).max(margin)),
        y.clamp(margin, (h - mh - margin).max(margin)),
        mw,
        mh,
    );
    if ui.input().pressed
        && ui
            .input()
            .pointer
            .is_some_and(|(px, py)| !r.contains(px, py))
    {
        ui.local_mut("pin-confirm-destroy", || false, |c| *c = false);
        pin.interaction.menu = None;
        return;
    }
    let confirming_destroy = ui.local("pin-confirm-destroy", || false);
    let show_shortcut = mw >= 176.;
    let (sc_copy, sc_save, sc_close, sc_destroy) = if cfg!(target_os = "macos") {
        ("⌘C", "⌘S", "⌘W", "⇧Esc")
    } else {
        ("Ctrl+C", "Ctrl+S", "Ctrl+W", "Shift+Esc")
    };
    let mut done = true;
    ui.with_theme(cpui::Theme::light(), |ui| {
        ui.column()
            .offset(r.x, r.y)
            .size(mw, mh)
            .bg(Color::hex(0xffffff).alpha(0.97))
            .border(1, Color::hex(0x111827).alpha(0.11))
            .rounded(10)
            .shadow_lg()
            .p(4)
            .children(|ui| {
                ui.scroll().w_fill().h_fill().children(|ui| {
                    ui.column().gap(1).w_fill().children(|ui| {
                        let copy_image = menu_item(
                            ui,
                            IconName::Copy,
                            "复制图像",
                            Some(sc_copy),
                            None,
                            false,
                            show_shortcut,
                        );
                        let save_image = menu_item(
                            ui,
                            IconName::Download,
                            "另存图像…",
                            Some(sc_save),
                            None,
                            false,
                            show_shortcut,
                        );
                        menu_divider(ui);
                        let toolbar = menu_item(
                            ui,
                            IconName::Edit,
                            "编辑工具条",
                            None,
                            Some(pin.toolbar_visible),
                            false,
                            show_shortcut,
                        );
                        let annotations = menu_item(
                            ui,
                            if pin.annotations_visible {
                                IconName::Eye
                            } else {
                                IconName::EyeOff
                            },
                            "显示标注",
                            None,
                            Some(pin.annotations_visible),
                            false,
                            show_shortcut,
                        );
                        let top = menu_item(
                            ui,
                            IconName::Pin,
                            "保持置顶",
                            None,
                            Some(pin.always_on_top),
                            false,
                            show_shortcut,
                        );
                        menu_divider(ui);
                        let close = menu_item(
                            ui,
                            IconName::Close,
                            "关闭贴图",
                            Some(sc_close),
                            None,
                            false,
                            show_shortcut,
                        );
                        let destroy = menu_item(
                            ui,
                            IconName::Trash,
                            if confirming_destroy {
                                "确认彻底销毁？"
                            } else {
                                "彻底销毁"
                            },
                            if confirming_destroy {
                                None
                            } else {
                                Some(sc_destroy)
                            },
                            None,
                            true,
                            show_shortcut,
                        );
                        if copy_image {
                            copy(ui, pin)
                        } else if save_image {
                            save(ui)
                        } else if toolbar {
                            if pin.toolbar_visible {
                                pin.hide_toolbar()
                            } else {
                                pin.toolbar_visible = true
                            }
                        } else if annotations {
                            pin.toggle_annotations_visible()
                        } else if top {
                            pin.always_on_top = !pin.always_on_top;
                            ui.set_always_on_top(pin.always_on_top)
                        } else if close {
                            pin.interaction.destroy = false;
                            pin.interaction.closing = true;
                        } else if destroy {
                            if confirming_destroy {
                                pin.interaction.destroy = true;
                                pin.interaction.closing = true;
                            } else {
                                ui.local_mut("pin-confirm-destroy", || false, |c| *c = true);
                                done = false;
                                ui.request_repaint();
                            }
                        } else {
                            done = false;
                        }
                    });
                });
            });
    });
    if done {
        ui.local_mut("pin-confirm-destroy", || false, |c| *c = false);
        pin.interaction.menu = None;
        ui.request_repaint()
    }
}

fn image_position(ui: &Ui, pin: &Pin) -> (f32, f32) {
    ui.window_position()
        .map(|(x, y)| (x + SHADOW_PAD, y + SHADOW_PAD))
        .unwrap_or_else(|| {
            let r = pin.logical_bounds();
            (r.x, r.y)
        })
}
fn apply_zoom(ui: &mut Ui, pin: &mut Pin, zoom: f64, (ax, ay): (f32, f32), image: Rect) {
    let (w, h) = (image.w, image.h);
    let (wx, wy) = image_position(ui, pin);
    let scale = ui.scale_factor().max(1.) as f64;
    pin.scale = scale;
    let bounds = &mut pin.bounds;
    pin.zoom = zoom.clamp(0.1, 4.);
    bounds.width = (pin.rgba.width() as f64 * pin.zoom).round().max(1.) as u32;
    bounds.height = (pin.rgba.height() as f64 * pin.zoom).round().max(1.) as u32;
    bounds.x =
        (wx as f64 * scale + (w as f64 * scale - bounds.width as f64) * ax as f64).round() as i32;
    bounds.y =
        (wy as f64 * scale + (h as f64 * scale - bounds.height as f64) * ay as f64).round() as i32;
    let r = pin.logical_bounds();
    ui.set_window_position(r.x - SHADOW_PAD, r.y - SHADOW_PAD);
    ui.set_window_size(r.w + 2. * SHADOW_PAD, r.h + 2. * SHADOW_PAD);
    ui.request_repaint();
}

fn interact(ui: &mut Ui, pin: &mut Pin, scale: f32, image: Rect) {
    let input = ui.input();
    let outside = input.pointer.is_some_and(|(x, y)| !image.contains(x, y));
    if outside
        && !input.cancel
        && pin.interaction.moving.is_none()
        && pin.interaction.draft.is_none()
        && pin.interaction.object_drag.is_none()
    {
        return;
    }
    if input.cancel || input.secondary {
        pin.interaction.moving = None;
        pin.interaction.draft = None;
        pin.interaction.object_drag = None;
        if input.secondary && pin.interaction.text.is_none() {
            let pointer = input.pointer;
            ui.local_mut("pin-confirm-destroy", || false, |c| *c = false);
            pin.interaction.menu = if pin.interaction.menu.is_some() {
                None
            } else {
                pointer
            };
        }
        return;
    }
    if pin.interaction.menu.is_some() || pin.interaction.text.is_some() {
        return;
    }
    let editing = pin.toolbar_visible && pin.annotations_visible;
    let center = (0.5, 0.5);
    if input.middle_pressed {
        pin.interaction.moving = None;
        pin.interaction.draft = None;
        pin.interaction.object_drag = None;
        pin.interaction.last_click = None;
        pin.opacity = 1.;
        apply_zoom(ui, pin, 1., center, image);
        hud_notice(pin, "100% · 不透明度 100%".into());
        return;
    }
    if pin.interaction.moving.is_none()
        && pin.interaction.draft.is_none()
        && pin.interaction.object_drag.is_none()
    {
        if input.scroll != 0. && input.command {
            pin.opacity = ((pin.opacity - input.scroll.signum() as f64 * 0.1).clamp(0.1, 1.) * 10.)
                .round()
                / 10.;
            hud_notice(
                pin,
                format!("不透明度 {}%", (pin.opacity * 100.).round() as i32),
            );
            ui.request_repaint();
            return;
        }
        let zoom = match input.text.as_str() {
            "0" => Some(1.),
            "+" | "=" => Some(pin.zoom * 1.1),
            "-" => Some(pin.zoom / 1.1),
            _ => None,
        };
        if let Some(zoom) = zoom {
            apply_zoom(ui, pin, zoom, center, image);
            hud_notice(pin, format!("{}%", (pin.zoom * 100.).round() as i32));
            return;
        }
        if input.scroll != 0. {
            if editing
                && pin.tool != CaptureTool::Select
                && input.pointer.is_some_and(|(x, y)| image.contains(x, y))
            {
                pin.line_width =
                    (pin.line_width as i32 - input.scroll.signum() as i32).clamp(1, 32) as u8;
                hud_notice(pin, format!("线宽 {}px", pin.line_width));
                ui.request_repaint();
                return;
            }
            let anchor = input.pointer.map_or(center, |(x, y)| {
                ((x - image.x) / image.w, (y - image.y) / image.h)
            });
            let factor = if input.scroll < 0. { 1.1 } else { 1. / 1.1 };
            apply_zoom(ui, pin, pin.zoom * factor, anchor, image);
            hud_notice(pin, format!("{}%", (pin.zoom * 100.).round() as i32));
            return;
        }
    }
    if pin.interaction.menu.is_none()
        && pin.interaction.text.is_none()
        && let Some((px, py)) = input.pointer
        && image.contains(px, py)
    {
        let tool = if editing {
            &pin.tool
        } else {
            &CaptureTool::Select
        };
        let cursor = if pin.interaction.moving.is_some() {
            CursorIcon::Grabbing
        } else if pin.interaction.object_drag.is_some() {
            CursorIcon::Move
        } else if pin.interaction.draft.is_some() {
            CursorIcon::Crosshair
        } else {
            match tool {
                CaptureTool::Select => {
                    if editing
                        && hit_annotation(&pin.annotations.items, scale, px - image.x, py - image.y)
                            .is_some()
                    {
                        CursorIcon::Move
                    } else {
                        CursorIcon::Grab
                    }
                }
                CaptureTool::Text => CursorIcon::Text,
                _ => CursorIcon::Crosshair,
            }
        };
        ui.set_cursor(cursor);
    }
    let input = ui.input();
    if let Some((sx, sy, moved, native_anchor)) = pin.interaction.moving.clone() {
        if !moved {
            if !input.down || input.released {
                pin.interaction.moving = None;
                return;
            }
            let Some((px, py)) = input.pointer else {
                return;
            };
            if (px - image.x - sx).hypot(py - image.y - sy) <= 4. {
                return;
            }
            pin.interaction.last_click = None;
        }
        // Once dragging, the native button state remains available outside the window.
        let Some(anchor) = native_anchor else {
            ui.drag_window();
            pin.interaction.moving = None;
            return;
        };
        let Ok(Some((anchor, win_rect))) = surface::drag_pin(ui, Some(anchor)) else {
            pin.interaction.moving = None;
            return;
        };
        pin.scale = ui.scale_factor().max(1.) as f64;
        let pad_px = (SHADOW_PAD as f64 * pin.scale).round() as i32;
        let padding = (2 * pad_px).max(0) as u32;
        pin.bounds.x = win_rect.x + pad_px;
        pin.bounds.y = win_rect.y + pad_px;
        pin.bounds.width = win_rect.width.saturating_sub(padding).max(1);
        pin.bounds.height = win_rect.height.saturating_sub(padding).max(1);
        pin.interaction.moving = Some((sx, sy, true, Some(anchor)));
        ui.request_repaint_after(Duration::from_millis(8));
        return;
    }
    let Some((x, y)) = input.pointer else {
        if !input.down {
            pin.interaction.draft = None;
            pin.interaction.object_drag = None;
        }
        return;
    };
    let (x, y) = (x - image.x, y - image.y);
    let point = AnnotationPoint {
        x: (x / scale).clamp(0., (pin.rgba.width() - 1) as f32) as f64,
        y: (y / scale).clamp(0., (pin.rgba.height() - 1) as f32) as f64,
    };
    if input.pressed {
        pin.error = None;
        pin.interaction.notice = None;
        use CaptureTool::*;
        let tool = if editing { pin.tool.clone() } else { Select };
        let now = Instant::now();
        let double = pin
            .interaction
            .last_click
            .take()
            .is_some_and(|(time, (px, py))| {
                now.duration_since(time) <= Duration::from_millis(350)
                    && (x - px).hypot(y - py) <= 6.
            });
        let hit = if editing {
            hit_annotation(&pin.annotations.items, scale, x, y)
        } else {
            None
        };
        if double {
            if let Some(text) = hit.filter(|hit| matches!(hit.tool, AnnotationTool::Text)) {
                pin.selected_annotation = Some(text.id.clone());
                pin.interaction.text = Some(TextDraft::edit(text));
            } else if tool == Select && !editing {
                pin.interaction.destroy = false;
                pin.interaction.closing = true;
            }
            ui.request_repaint();
            return;
        }
        pin.interaction.last_click = Some((now, (x, y)));
        let tool = match tool {
            Select => {
                pin.selected_annotation = hit.map(|hit| hit.id.clone());
                if input.down && !input.released {
                    if let Some(hit) = hit {
                        pin.interaction.object_drag = Some((point, false, (**hit).clone()));
                    } else {
                        let native_anchor = surface::drag_pin(ui, None)
                            .ok()
                            .flatten()
                            .map(|(anchor, _)| anchor);
                        pin.interaction.moving = Some((x, y, false, native_anchor));
                    }
                }
                return;
            }
            Text => {
                if hit.is_some_and(|hit| matches!(hit.tool, AnnotationTool::Text)) {
                    return;
                }
                pin.selected_annotation = None;
                pin.interaction.text = Some(TextDraft {
                    id: uuid::Uuid::new_v4().to_string(),
                    point,
                    text: String::new(),
                    color: pin.color.clone(),
                    width: pin.line_width,
                });
                return;
            }
            Rectangle => AnnotationTool::Rectangle,
            Ellipse => AnnotationTool::Ellipse,
            Arrow => AnnotationTool::Arrow,
            Pen => AnnotationTool::Pen,
            Mosaic => AnnotationTool::Mosaic,
        };
        pin.selected_annotation = None;
        pin.interaction.draft = Some(item(pin, tool, point.clone()));
    }
    if let Some((start, moved, original)) = &mut pin.interaction.object_drag {
        let (dx, dy) = (point.x - start.x, point.y - start.y);
        *moved |= dx.hypot(dy) > 4. / f64::from(scale);
        if *moved {
            pin.interaction.last_click = None;
            pin.interaction.draft = Some(translate_annotation(original, dx, dy));
        }
        if input.released || !input.down {
            pin.interaction.object_drag = None;
            if let Some(item) = pin.interaction.draft.take() {
                pin.annotations.snapshot();
                pin.annotations.replace_by_id(item);
            }
        }
    } else if let Some(mut draft) = pin.interaction.draft.take() {
        let pen = matches!(draft.tool, AnnotationTool::Pen);
        let point = if pen {
            point
        } else {
            draft.points.truncate(1);
            let first = &draft.points[0];
            annotations::constrained_end(
                draft.tool.clone(),
                (first.x, first.y),
                (point.x, point.y),
                input.shift,
                (
                    (pin.rgba.width() - 1) as f64,
                    (pin.rgba.height() - 1) as f64,
                ),
            )
        };
        if draft
            .points
            .last()
            .is_none_or(|p| p.x != point.x || p.y != point.y)
        {
            draft.points.push(point)
        }
        if input.released {
            // Keep a first click on text from covering it before the double click.
            let text_click = pin.interaction.last_click.is_some_and(|(_, (sx, sy))| {
                (x - sx).hypot(y - sy) <= 4.
                    && hit_annotation(&pin.annotations.items, scale, sx, sy)
                        .is_some_and(|hit| matches!(hit.tool, AnnotationTool::Text))
            });
            if !text_click && (pen || draft.points.len() > 1) {
                pin.interaction.last_click = None;
                commit(pin, draft)
            }
        } else if input.down {
            pin.interaction.draft = Some(draft)
        }
    }
}

pub fn show(ui: &mut Ui, pin: &mut Pin) {
    if ui.local_mut(
        "pin-surface-configured",
        || false,
        |set| !std::mem::replace(set, true),
    ) {
        surface::configure_pin_surface(ui);
    }
    let prev_bounds = pin.bounds;
    let prev_scale = pin.scale;
    let prev_top = pin.always_on_top;
    let prev_selected = pin.selected_annotation.clone();
    let prev_visible = pin.annotations_visible;
    let prev_width = pin.line_width;
    commands(ui, pin, false);
    let (w, h) = ui.window_size();
    if w <= 0. || h <= 0. {
        return;
    }
    let pad = SHADOW_PAD;
    let img_w = (w - 2. * pad).max(1.);
    let img_h = (h - 2. * pad).max(1.);
    let scale = img_w / pin.rgba.width() as f32;
    let already_open = pin.interaction.text.is_some();
    interact(ui, pin, scale, Rect::new(pad, pad, img_w, img_h));
    // The native window may still report its old position after zoom.
    #[cfg(not(windows))]
    if pin.interaction.moving.is_none()
        && pin.bounds == prev_bounds
        && let Some((x, y)) = ui.window_position()
    {
        pin.scale = ui.scale_factor().max(1.) as f64;
        pin.bounds.x = ((x + pad) as f64 * pin.scale).round() as i32;
        pin.bounds.y = ((y + pad) as f64 * pin.scale).round() as i32;
    }
    if !pin.toolbar_visible || !pin.annotations_visible {
        pin.color_picker_open = false;
    }
    let progress = (pin.created_at.elapsed().as_secs_f32() / 0.20).min(1.);
    let fade = (1. - (1. - progress).powi(3)) * pin.opacity as f32;
    if progress < 1. {
        ui.request_repaint_after(Duration::from_millis(16));
    }
    ui.stack().size(w, h).children(|ui| {
        ui.canvas(w, h).paint(|p| {
            for (spread, alpha) in [(14., 0.025), (10., 0.04), (6., 0.07), (3., 0.11)] {
                let mut path = cpui::Path::new();
                path.rounded_rect(
                    Rect::new(
                        pad - spread,
                        pad - spread + 2.,
                        img_w + 2. * spread,
                        img_h + 2. * spread,
                    ),
                    spread,
                );
                path.rounded_rect(Rect::new(pad, pad, img_w, img_h), 0.);
                p.fill_path(
                    &path,
                    cpui::FillRule::EvenOdd,
                    Color::hex(0x000000).alpha(alpha * fade),
                );
            }
        });
        ui.stack()
            .offset(pad, pad)
            .size(img_w, img_h)
            .opacity(pin.opacity as f32)
            .children(|ui| {
                ui.image(&pin.bitmap).size(img_w, img_h);
                ui.canvas(img_w, img_h).paint(|p| {
                    if pin.annotations_visible {
                        pin.annotations.paint_editor(
                            p,
                            &pin.rgba,
                            scale,
                            pin.interaction.draft.as_ref(),
                            pin.interaction.text.as_ref(),
                        );
                    }
                });
                if pin.toolbar_visible
                    && pin.annotations_visible
                    && pin.interaction.text.is_none()
                    && let Some(id) = &pin.selected_annotation
                    && let Some(bounds) =
                        pin.annotations
                            .selected_bounds(id, pin.interaction.draft.as_ref(), scale)
                {
                    ui.stack()
                        .offset(bounds.x, bounds.y)
                        .size(bounds.w, bounds.h)
                        .border(1, Color::hex(0xda9b2d))
                        .border_dashed()
                        .children(|_| {});
                }
            });
        if let Some(err) = pin.error.as_deref() {
            let mut dismiss = false;
            ui.with_theme(cpui::Theme::dark(), |ui| {
                ui.row()
                    .offset(pad + 6., pad + 6.)
                    .max_w((img_w - 12.).max(80.))
                    .px(8)
                    .py(6)
                    .gap(6)
                    .items_center()
                    .rounded(6)
                    .bg(Color::hex(0x7f2833).alpha(0.95))
                    .children(|ui| {
                        ui.text(err)
                            .w_fill()
                            .text_size(12)
                            .text_color(Color::hex(0xffffff));
                        dismiss = ui
                            .button("关闭错误提示")
                            .icon(IconName::Close)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip("关闭")
                            .clicked();
                    });
            });
            if dismiss {
                pin.error = None;
            }
        } else if let Some((message, at)) = pin
            .interaction
            .notice
            .as_ref()
            .filter(|(_, t)| t.elapsed() < Duration::from_secs(2))
        {
            ui.row()
                .offset(pad + 6., pad + 6.)
                .px(8)
                .py(4)
                .rounded(6)
                .bg(Color::hex(0x17191d).alpha(0.90))
                .border(1, Color::hex(0xffffff).alpha(0.14))
                .children(|ui| {
                    ui.text(message.as_ref())
                        .text_size(12)
                        .tabular_nums(true)
                        .text_color(Color::hex(0xf8fafc));
                });
            let remaining = Duration::from_secs(2).saturating_sub(at.elapsed());
            ui.request_repaint_after(remaining);
        }
        editor(ui, pin, img_w, img_h, scale, already_open);
        if let Some(pos) = pin.interaction.menu {
            menu(ui, pin, pos, w, h)
        }
    });
    if pin.toolbar_visible
        && (pin.bounds != prev_bounds
            || pin.scale != prev_scale
            || pin.always_on_top != prev_top
            || pin.selected_annotation != prev_selected
            || pin.annotations_visible != prev_visible
            || pin.line_width != prev_width)
    {
        ui.waker().wake();
    }
}
