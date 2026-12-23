use crate::capture::{save_rgba_to_path, scene, session::PinWindowState as Pin, surface};
use cpui::{Color, FileDialog, FileDialogOutcome, Key, Painter, Rect, Shortcut, Ui};
use popper_core::capture::{AnnotationPoint, AnnotationTool, CaptureAnnotation, CaptureTool};
use std::time::{Duration, Instant};

const SAVE: &str = "pin-png";

fn output(pin: &Pin) -> std::borrow::Cow<'_, image::RgbaImage> {
    if pin.annotations_visible && !pin.annotations.is_empty() {
        std::borrow::Cow::Owned(scene::render_scene_rgba(&pin.rgba, &pin.annotations))
    } else {
        std::borrow::Cow::Borrowed(&pin.rgba)
    }
}

fn feedback(pin: &mut Pin, result: Result<(), String>, label: &'static str) {
    pin.error = result.err();
    pin.interaction.notice = pin.error.is_none().then(|| (label, Instant::now()));
}

pub(super) fn copy(pin: &mut Pin) {
    let result = surface::copy_rgba_to_clipboard(&output(pin));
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
                .and_then(|path| save_rgba_to_path(&output(pin), path)),
            FileDialogOutcome::Cancelled => return,
            _ => Err("无法打开保存对话框".into()),
        };
        feedback(pin, result, "已保存");
        ui.waker().wake();
    }
    if ui.take_key(Key::Escape) {
        if pin.interaction.text.take().is_none() {
            if toolbar {
                pin.hide_toolbar();
            } else {
                pin.interaction.closing = true;
            }
        }
        ui.request_repaint();
    }
    if pin.interaction.text.is_none() && pin.interaction.draft.is_none() {
        if ui.take_key(Key::Undo) {
            history(pin, false)
        }
        if ui.take_key(Key::Redo) || ui.shortcut_pressed(Shortcut::command('y')) {
            history(pin, true)
        }
    }
}
fn outline(p: &mut Painter, r: Rect, c: Color) {
    let (l, t, b, right) = (r.x, r.y, r.y + r.h, r.x + r.w);
    for (from, to) in [
        ((l, t), (right, t)),
        ((right, t), (right, b)),
        ((right, b), (l, b)),
        ((l, b), (l, t)),
    ] {
        p.line(from, to, 2., c);
    }
}

pub(super) fn history(a: &mut Pin, redo: bool) {
    let (from, to) = if redo {
        (&mut a.redo_stack, &mut a.annotations)
    } else {
        (&mut a.annotations, &mut a.redo_stack)
    };
    if let Some(item) = from.pop() {
        to.push(item)
    }
}

fn item(
    pin: &Pin,
    tool: AnnotationTool,
    start: AnnotationPoint,
    text: Option<String>,
) -> CaptureAnnotation {
    CaptureAnnotation {
        id: uuid::Uuid::new_v4().to_string(),
        tool,
        points: vec![start],
        color: pin.color.clone(),
        width: pin.line_width.into(),
        text,
    }
}
fn commit(pin: &mut Pin, annotation: CaptureAnnotation) {
    pin.annotations.push(annotation);
    pin.redo_stack.clear();
    pin.annotations_visible = true;
}
fn editor(ui: &mut Ui, pin: &mut Pin, w: f32, h: f32, scale: f32) {
    let Some((anchor, text)) = &mut pin.interaction.text else {
        return;
    };
    let width = w.min(290.);
    let x = (anchor.x as f32 * scale).min(w - width);
    let y = (anchor.y as f32 * scale).min((h - 40.).max(0.));
    let submit = ui.input().preedit.is_empty() && ui.take_key(Key::Enter);
    ui.row()
        .offset(x, y)
        .size(width, 40.)
        .p(4)
        .bg_surface()
        .children(|ui| {
            let response = ui
                .text_input(text)
                .autofocus()
                .placeholder("输入文字")
                .w_fill()
                .response();
            ui.focus(&response);
        });
    if submit && let Some((anchor, text)) = pin.interaction.text.take() {
        if !text.trim().is_empty() {
            commit(pin, item(pin, AnnotationTool::Text, anchor, Some(text)));
        }
        ui.request_repaint();
    }
}
fn menu(ui: &mut Ui, pin: &mut Pin, (x, y): (f32, f32), w: f32, h: f32) {
    let (mw, mh) = (w.min(166.), h.min(310.));
    let r = Rect::new(x.min(w - mw).max(0.), y.min(h - mh).max(0.), mw, mh);
    if ui.input().pressed && ui.input().pointer.is_some_and(|(x, y)| !r.contains(x, y)) {
        pin.interaction.menu = None;
        return;
    }
    let mut done = true;
    ui.column()
        .offset(r.x, r.y)
        .size(mw, mh)
        .bg_surface()
        .rounded(8)
        .p(4)
        .children(|ui| {
            ui.scroll().w_fill().h_fill().children(|ui| {
                ui.column().gap(2).w_fill().children(|ui| {
                    let mut action = |name: &str| ui.button(name).small().w_fill().clicked();
                    if action(if pin.toolbar_visible {
                        "收起工具条"
                    } else {
                        "展开工具条"
                    }) {
                        if pin.toolbar_visible {
                            pin.hide_toolbar();
                        } else {
                            pin.toolbar_visible = true;
                        }
                    } else if action(if pin.annotations_visible {
                        "隐藏标注"
                    } else {
                        "显示标注"
                    }) {
                        pin.annotations_visible = !pin.annotations_visible
                    } else if action(if pin.always_on_top {
                        "取消置顶"
                    } else {
                        "置顶"
                    }) {
                        pin.always_on_top = !pin.always_on_top;
                        ui.set_always_on_top(pin.always_on_top)
                    } else if action("复制") {
                        copy(pin)
                    } else if action("保存 PNG") {
                        save(ui)
                    } else if action("关闭贴图") {
                        pin.interaction.closing = true
                    } else {
                        done = false;
                        for value in [100, 80, 60, 40] {
                            if action(&format!("透明度 {value}%")) {
                                pin.opacity = value as f64 / 100.;
                                done = true;
                            }
                        }
                    }
                });
            });
        });
    if done {
        pin.interaction.menu = None;
        ui.request_repaint()
    }
}

fn interact(ui: &mut Ui, pin: &mut Pin, scale: f32) {
    let input = ui.input();
    if input.cancel || input.secondary {
        pin.interaction.moving = None;
        pin.interaction.draft = None;
        if input.secondary && pin.interaction.text.is_none() {
            pin.interaction.menu = if pin.interaction.menu.is_some() {
                None
            } else {
                input.pointer
            };
        }
        return;
    }
    if pin.interaction.menu.is_some() || pin.interaction.text.is_some() {
        return;
    }
    if pin.interaction.moving.is_none() && pin.interaction.draft.is_none() {
        let zoom = match input.text.as_str() {
            "0" => 1.,
            "+" | "=" => pin.zoom + 0.1,
            "-" => pin.zoom - 0.1,
            _ if input.scroll != 0. => pin.zoom + 0.1 * input.scroll.signum() as f64,
            _ => pin.zoom,
        }
        .clamp(0.25, 4.);
        if zoom != pin.zoom {
            pin.zoom = zoom;
            pin.bounds.width = (pin.rgba.width() as f64 * zoom).round().max(1.) as u32;
            pin.bounds.height = (pin.rgba.height() as f64 * zoom).round().max(1.) as u32;
            ui.set_window_size(pin.bounds.width as f32, pin.bounds.height as f32);
            return;
        }
    }
    let Some((x, y)) = input.pointer else {
        if !input.down {
            pin.interaction.draft = None;
            pin.interaction.moving = None;
        }
        return;
    };
    let point = AnnotationPoint {
        x: (x / scale).clamp(0., (pin.rgba.width() - 1) as f32) as f64,
        y: (y / scale).clamp(0., (pin.rgba.height() - 1) as f32) as f64,
    };
    if input.pressed {
        pin.error = None;
        pin.interaction.notice = None;
        use CaptureTool::*;
        let tool = match if pin.toolbar_visible {
            pin.tool.clone()
        } else {
            Select
        } {
            Select => {
                if !input.released {
                    pin.interaction.moving = Some((x, y))
                }
                return;
            }
            Text => {
                pin.interaction.text = Some((point, String::new()));
                return;
            }
            Rectangle => AnnotationTool::Rectangle,
            Ellipse => AnnotationTool::Ellipse,
            Arrow => AnnotationTool::Arrow,
            Pen => AnnotationTool::Pen,
            Mosaic => AnnotationTool::Mosaic,
        };
        pin.interaction.draft = Some(item(pin, tool, point.clone(), None));
    }
    if let Some((sx, sy)) = pin.interaction.moving {
        let (wx, wy) = ui
            .window_position()
            .unwrap_or((pin.bounds.x as f32, pin.bounds.y as f32));
        pin.bounds.x = (wx + x - sx).round() as i32;
        pin.bounds.y = (wy + y - sy).round() as i32;
        if input.released || !input.down {
            pin.interaction.moving = None;
        }
        ui.set_window_position(pin.bounds.x as f32, pin.bounds.y as f32);
    } else if let Some(mut draft) = pin.interaction.draft.take() {
        let pen = matches!(draft.tool, AnnotationTool::Pen);
        if !pen {
            draft.points.truncate(1)
        }
        if draft
            .points
            .last()
            .is_none_or(|p| p.x != point.x || p.y != point.y)
        {
            draft.points.push(point)
        }
        if input.released {
            if pen || draft.points.len() > 1 {
                commit(pin, draft)
            }
        } else if input.down {
            pin.interaction.draft = Some(draft)
        }
    }
}

pub fn show(ui: &mut Ui, pin: &mut Pin) {
    commands(ui, pin, false);
    let (w, h) = ui.window_size();
    if w <= 0. || h <= 0. {
        return;
    }
    let scale = w / pin.rgba.width() as f32;
    interact(ui, pin, scale);
    ui.stack().size(w, h).children(|ui| {
        ui.image(&pin.bitmap).size(w, h);
        ui.canvas(w, h).paint(|p| {
            if pin.annotations_visible {
                scene::paint_annotations(p, &pin.rgba, &pin.annotations, scale, (0., 0.));
            }
            if let Some(draft) = &pin.interaction.draft {
                scene::paint_annotations(
                    p,
                    &pin.rgba,
                    std::slice::from_ref(draft),
                    scale,
                    (0., 0.),
                );
            }
            outline(
                p,
                Rect::new(1., 1., w - 2., h - 2.),
                Color::hex(0x32d9ff).alpha(pin.opacity as f32),
            );
        });
        if let Some(message) = pin.error.as_deref().or_else(|| {
            pin.interaction
                .notice
                .filter(|(_, t)| t.elapsed() < Duration::from_secs(2))
                .map(|(msg, _)| msg)
        }) {
            ui.row()
                .offset(6, 6)
                .p(5)
                .rounded(6)
                .bg_surface()
                .children(|ui| {
                    ui.text(message);
                });
            if pin.error.is_none() {
                ui.request_repaint_after(Duration::from_secs(2))
            }
        }
        editor(ui, pin, w, h, scale);
        if let Some(pos) = pin.interaction.menu {
            menu(ui, pin, pos, w, h)
        }
    });
}
