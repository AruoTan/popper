use crate::{
    app::PopperApp,
    capture::{
        self, Output, scene,
        session::{ActiveCapture, CaptureMode, Drag},
    },
    platform,
};
use cpui::{Color, FileDialog, FileDialogOutcome, Font, IconName, Key, Painter, Rect, Ui};
use popper_core::capture::{
    AnnotationPoint, AnnotationTool, CaptureAnnotation, CaptureCandidate, CaptureColorFormat,
    CapturePoint, CaptureRect, CaptureTool, color, hit_test,
};
use std::time::{Duration, Instant};

const SAVE: &str = "capture-save-png";
const HANDLES: [(i32, i32); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
];
type Pixel = (i32, i32);

struct View {
    w: f32,
    h: f32,
    scale: f32,
    button_height: f32,
}

impl View {
    fn rect(&self, r: CaptureRect) -> Rect {
        Rect::new(
            r.x as f32 * self.scale,
            r.y as f32 * self.scale,
            r.width as f32 * self.scale,
            r.height as f32 * self.scale,
        )
    }
    fn pixel(&self, a: &ActiveCapture, (x, y): (f32, f32)) -> Pixel {
        (
            (x / self.scale)
                .floor()
                .clamp(0., (a.screen.width - 1) as f32) as i32,
            (y / self.scale)
                .floor()
                .clamp(0., (a.screen.height - 1) as f32) as i32,
        )
    }
}

fn handle_at(r: Rect, (dx, dy): Pixel) -> (f32, f32) {
    (
        r.x + r.w * (dx + 1) as f32 / 2.,
        r.y + r.h * (dy + 1) as f32 / 2.,
    )
}

fn hover(a: &mut ActiveCapture, (x, y): Pixel, scroll: f32) {
    let mut items = vec![];
    if let Some(t) = a.targets.iter().find(|t| t.rect.contains(x, y)) {
        items.extend(t.controls.iter().filter(|c| c.rect.contains(x, y)).cloned());
        items.push(CaptureCandidate {
            rect: t.rect,
            label: t.label.clone(),
        });
    }
    items.push(CaptureCandidate {
        rect: CaptureRect {
            x: 0,
            y: 0,
            ..a.screen
        },
        label: "全屏".into(),
    });
    let chain = hit_test::candidate_chain(items, x, y);
    if !chain
        .iter()
        .map(|c| c.rect)
        .eq(a.hover_candidates.iter().map(|c| c.rect))
    {
        a.candidate_index = 0;
    }
    if scroll != 0. {
        a.candidate_index = a
            .candidate_index
            .saturating_add_signed(if scroll < 0. { 1 } else { -1 })
            .min(chain.len().saturating_sub(1));
    }
    a.hover_candidates = chain;
}

fn point((x, y): Pixel) -> AnnotationPoint {
    AnnotationPoint {
        x: x.into(),
        y: y.into(),
    }
}

fn annotation(
    a: &ActiveCapture,
    tool: AnnotationTool,
    start: Pixel,
    text: Option<String>,
) -> CaptureAnnotation {
    CaptureAnnotation {
        id: uuid::Uuid::new_v4().to_string(),
        tool,
        points: vec![point(start)],
        color: a.color.clone(),
        width: a.line_width.into(),
        text,
    }
}

fn begin(a: &mut ActiveCapture, v: &View, pos: (f32, f32), start: Pixel) {
    let Some(r) = a.selection else {
        a.drag = Some(Drag::Select(start));
        return;
    };
    let inside = r.contains(start.0, start.1);
    if a.tool == CaptureTool::Select {
        let hit = HANDLES
            .into_iter()
            .filter_map(|h| {
                let (x, y) = handle_at(v.rect(r), h);
                let d = (pos.0 - x).hypot(pos.1 - y);
                (d <= 7.).then_some((h, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if hit.is_some() || inside {
            a.drag = Some(Drag::Adjust {
                start,
                rect: r,
                handle: hit.map_or((0, 0), |h| h.0),
            });
        }
        return;
    }
    if !inside {
        return;
    }
    let tool = match a.tool {
        CaptureTool::Select => return,
        CaptureTool::Text => {
            a.drag = Some(Drag::Text(start));
            return;
        }
        CaptureTool::Arrow => AnnotationTool::Arrow,
        CaptureTool::Rectangle => AnnotationTool::Rectangle,
        CaptureTool::Ellipse => AnnotationTool::Ellipse,
        CaptureTool::Pen => AnnotationTool::Pen,
        CaptureTool::Mosaic => AnnotationTool::Mosaic,
    };
    a.draft_annotation = Some(annotation(a, tool, start, None));
    a.drag = Some(Drag::Draw);
}

fn adjust_axis(lo: i32, size: u32, limit: u32, delta: i32, edge: i32, moving: bool) -> (i32, u32) {
    if moving {
        return ((lo + delta).clamp(0, (limit - size) as i32), size);
    }
    let hi = lo + size as i32;
    let (l, h) = match edge {
        -1 => ((lo + delta).clamp(0, hi - 1), hi),
        1 => (lo, (hi + delta).clamp(lo + 1, limit as i32)),
        _ => (lo, hi),
    };
    (l, (h - l) as u32)
}

fn commit(a: &mut ActiveCapture, item: CaptureAnnotation) {
    a.annotations.push(item);
    a.redo_stack.clear();
}

fn drag(a: &mut ActiveCapture, (x, y): Pixel, released: bool) {
    match a.drag {
        None => return,
        Some(Drag::Select((sx, sy))) => {
            if a.selection.is_some() || ((x - sx) as f32).hypot((y - sy) as f32) >= 4. {
                a.selection = Some(CaptureRect {
                    x: x.min(sx),
                    y: y.min(sy),
                    width: x.abs_diff(sx).max(1),
                    height: y.abs_diff(sy).max(1),
                });
            } else if released {
                a.selection = a.hover_candidates.get(a.candidate_index).map(|c| c.rect);
            }
        }
        Some(Drag::Adjust {
            start,
            rect: r,
            handle: h,
        }) => {
            let moving = h == (0, 0);
            let (x, width) = adjust_axis(r.x, r.width, a.screen.width, x - start.0, h.0, moving);
            let (y, height) = adjust_axis(r.y, r.height, a.screen.height, y - start.1, h.1, moving);
            a.selection = Some(CaptureRect {
                x,
                y,
                width,
                height,
            });
        }
        Some(Drag::Text((x, y))) => {
            if released {
                a.text_draft = Some((CapturePoint { x, y }, String::new()));
            }
        }
        Some(Drag::Draw) => {
            if let (Some(r), Some(item)) = (a.selection, &mut a.draft_annotation) {
                let p = point((
                    x.clamp(r.x, r.x + r.width as i32 - 1),
                    y.clamp(r.y, r.y + r.height as i32 - 1),
                ));
                if !matches!(item.tool, AnnotationTool::Pen) {
                    item.points.truncate(1)
                }
                if item
                    .points
                    .last()
                    .is_none_or(|last| last.x != p.x || last.y != p.y)
                {
                    item.points.push(p)
                }
            }
            if released
                && let Some(item) = a.draft_annotation.take()
                && (item.points.len() > 1 || matches!(item.tool, AnnotationTool::Pen))
            {
                commit(a, item);
            }
        }
    }
    if released {
        a.drag = None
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

fn overlay(p: &mut Painter, a: &ActiveCapture, v: &View) {
    let dark = Color::hex(0x081126).alpha(0.52);
    let accent = Color::hex(0x32d9ff);
    scene::paint_annotations(p, &a.base_image, &a.annotations, v.scale, (0., 0.));
    scene::paint_annotations(
        p,
        &a.base_image,
        a.draft_annotation.as_slice(),
        v.scale,
        (0., 0.),
    );
    let candidate = a.hover_candidates.get(a.candidate_index);
    let Some(area) = a.selection.or_else(|| candidate.map(|c| c.rect)) else {
        p.rect(Rect::new(0., 0., v.w, v.h), dark);
        return;
    };
    let r = v.rect(area);
    let (right, bottom) = (r.x + r.w, r.y + r.h);
    for mask in [
        Rect::new(0., 0., v.w, r.y),
        Rect::new(0., bottom, v.w, v.h - bottom),
        Rect::new(0., r.y, r.x, r.h),
        Rect::new(right, r.y, v.w - right, r.h),
    ] {
        if mask.w > 0. && mask.h > 0. {
            p.rect(mask, dark)
        }
    }
    outline(p, r, accent);
    if a.selection.is_some() {
        for h in HANDLES {
            let (x, y) = handle_at(r, h);
            p.rounded(Rect::new(x - 4., y - 4., 8., 8.), 2., accent);
            p.rect(Rect::new(x - 2., y - 2., 4., 4.), Color::hex(0xffffff));
        }
    }
    let mut label = format!("{} × {}", area.width, area.height);
    if a.selection.is_none()
        && let Some(c) = candidate
    {
        label.push_str("  ");
        label.extend(c.label.chars().take(26));
    }
    let width = p.measure(Font::ui(13.), &label) + 16.;
    let x = r.x.min((v.w - width).max(0.));
    let y = if r.y >= 32. { r.y - 30. } else { r.y + 6. };
    p.rounded(Rect::new(x, y, width, 24.), 5., Color::hex(0x122239));
    p.text(Font::ui(13.), (x + 8., y + 4.), label, Color::hex(0xffffff));
}

fn magnifier(p: &mut Painter, a: &ActiveCapture, v: &View, pos: (f32, f32), value: &str) {
    let (px, py) = v.pixel(a, pos);
    let place = |at: f32, size: f32, limit: f32| {
        if at + size + 18. <= limit {
            at + 18.
        } else {
            (at - size - 18.).max(0.)
        }
    };
    let (x, y) = (place(pos.0, 148., v.w), place(pos.1, 192., v.h));
    let white = Color::hex(0xffffff);
    p.rounded(Rect::new(x, y, 148., 192.), 9., Color::hex(0x122239));
    for i in -5..=5 {
        for j in -5..=5 {
            if let Some(pixel) = a
                .base_image
                .get_pixel_checked((px + i) as u32, (py + j) as u32)
            {
                p.rect(
                    Rect::new(
                        x + 68. + 12. * i as f32,
                        y + 68. + 12. * j as f32,
                        11.5,
                        11.5,
                    ),
                    scene::to_cpui_color(pixel.0),
                );
            }
        }
    }
    outline(
        p,
        Rect::new(x + 67., y + 67., 14., 14.),
        Color::hex(0x111111),
    );
    outline(p, Rect::new(x + 68., y + 68., 12., 12.), white);
    for d in [-1., 1.] {
        p.line(
            (x + 74. + 8. * d, y + 74.),
            (x + 74. + 20. * d, y + 74.),
            2.,
            white,
        );
        p.line(
            (x + 74., y + 74. + 8. * d),
            (x + 74., y + 74. + 20. * d),
            2.,
            white,
        );
    }
    p.text(
        Font::ui(13.),
        (x + 9., y + 145.),
        format!("({px}, {py})"),
        white,
    );
    p.rounded(
        Rect::new(x + 10., y + 168., 14., 14.),
        3.,
        scene::to_cpui_color(a.base_image.get_pixel(px as u32, py as u32).0),
    );
    p.text(Font::ui(13.), (x + 31., y + 166.), value, white);
}

fn history(a: &mut ActiveCapture, redo: bool) {
    let (from, to) = if redo {
        (&mut a.redo_stack, &mut a.annotations)
    } else {
        (&mut a.annotations, &mut a.redo_stack)
    };
    if let Some(item) = from.pop() {
        to.push(item)
    }
}

fn dock(v: &View, selection: CaptureRect) -> Rect {
    let r = v.rect(selection);
    let w = v.w.min(410.);
    let rows = if w < 400. { 4. } else { 3. };
    let h = 6. + rows * (v.button_height + 6.);
    let x = (r.x + r.w - w).clamp(0., v.w - w);
    let y = if r.y + r.h + 8. + h <= v.h {
        r.y + r.h + 8.
    } else if r.y >= h + 8. {
        r.y - h - 8.
    } else {
        (v.h - h - 8.).max(0.)
    };
    Rect::new(x, y, w, h)
}

fn toolbar(ui: &mut Ui, a: &mut ActiveCapture, r: Rect, selection: CaptureRect) -> Option<Output> {
    use CaptureTool::*;
    let mut out = None;
    let narrow = r.w < 400.;
    ui.column()
        .offset(r.x, r.y)
        .size(r.w, r.h)
        .p(6)
        .gap(6)
        .rounded(10)
        .bg_surface()
        .children(|ui| {
            let gap = ((r.w - 12. - 9. * ui.theme().control_height_sm) / 8.).max(3.);
            ui.row().gap(gap).children(|ui| {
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
                        .w(((r.w - 36.) / 9.).min(40.))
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
                        .w(((r.w - 36.) / 9.).min(40.))
                        .tooltip(label)
                        .disabled(disabled)
                        .clicked()
                    {
                        history(a, redo)
                    }
                }
            });
            ui.row().gap(3).children(|ui| {
                let size = ((r.w - 45.) / 12.).min(30.);
                for hex in [
                    "#ff4545", "#ff9f0a", "#ffd60a", "#30d158", "#0a84ff", "#bf5af2", "#ffffff",
                    "#111111",
                ] {
                    let fill = scene::to_cpui_color(scene::parse_hex_color(hex));
                    let selected = a.color.eq_ignore_ascii_case(hex);
                    ui.row()
                        .w(size)
                        .rounded(6)
                        .bordered()
                        .bg(fill)
                        .children(|ui| {
                            if ui
                                .button(if selected { "✓" } else { "" })
                                .small()
                                .ghost()
                                .w(size)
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
                        .w(size)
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
            });
            let clean = a.annotations.is_empty();
            let modes = |ui: &mut Ui, a: &mut ActiveCapture| {
                if ui.button("滚动截图").small().disabled(!clean).clicked() {
                    a.mode = CaptureMode::Scrolling
                }
                if ui
                    .button("区域录屏")
                    .small()
                    .disabled(!clean || selection.width < 32 || selection.height < 32)
                    .clicked()
                {
                    a.mode = CaptureMode::Recording
                }
            };
            if narrow {
                ui.row().gap(3).children(|ui| modes(ui, a));
            }
            ui.row().gap(3).children(|ui| {
                if !narrow {
                    modes(ui, a)
                }
                if ui.button("贴图").small().clicked() {
                    out = Some(Output::Pin)
                }
                if ui.button("问 AI").small().clicked() {
                    out = Some(Output::Ask)
                }
                if ui.button("保存").small().clicked() {
                    a.saving = true;
                    ui.show_file_dialog(
                        SAVE,
                        FileDialog::save_file()
                            .title("保存截图")
                            .file_name("Popper-capture.png")
                            .filter("PNG 图片", &["png"]),
                    );
                }
                if ui.button("复制").small().primary().clicked() {
                    out = Some(Output::Copy)
                }
                if ui.button("取消").small().clicked() {
                    ui.request_close()
                }
            });
        });
    out
}

fn editor(ui: &mut Ui, a: &mut ActiveCapture, v: &View) {
    let Some((anchor, text)) = &mut a.text_draft else {
        return;
    };
    let w = v.w.min(290.);
    let x = (anchor.x as f32 * v.scale).min(v.w - w);
    let y = (anchor.y as f32 * v.scale).min((v.h - 46.).max(0.));
    let mut submit = ui.input().preedit.is_empty() && ui.take_key(Key::Enter);
    ui.row()
        .offset(x, y)
        .size(w, 46.)
        .p(6)
        .gap(4)
        .rounded(8)
        .bg_surface()
        .children(|ui| {
            let response = ui
                .text_input(text)
                .autofocus()
                .placeholder("输入文字")
                .w_fill()
                .response();
            ui.focus(&response);

            submit |= ui.button("确定").primary().clicked();
        });
    if submit
        && let Some((p, text)) = a.text_draft.take()
        && !text.trim().is_empty()
    {
        commit(
            a,
            annotation(a, AnnotationTool::Text, (p.x, p.y), Some(text)),
        );
    }
}

fn save_result(ui: &mut Ui, app: &mut PopperApp) {
    let Some(result) = ui.file_dialog_outcome(SAVE) else {
        return;
    };
    let Some(a) = app.capture.active.as_mut() else {
        return;
    };
    if !a.saving {
        return;
    }
    a.saving = false;
    let saved = match result {
        FileDialogOutcome::Chosen(paths) => {
            let Some(path) = paths.first() else { return };
            app.capture
                .composite_cropped()
                .and_then(|(image, _)| capture::save_rgba_to_path(&image, path))
        }
        FileDialogOutcome::Cancelled => return,
        _ => Err("无法打开保存对话框".into()),
    };
    match saved {
        Ok(()) => ui.request_close(),
        Err(e) => {
            if let Some(a) = app.capture.active.as_mut() {
                a.error = Some(format!("保存失败：{e}"))
            }
        }
    }
}

pub(crate) fn show(ui: &mut Ui, app: &mut PopperApp) {
    save_result(ui, app);
    let Some(a) = app.capture.active.as_mut() else {
        return;
    };
    let (w, h) = ui.window_size();
    if w <= 0. || h <= 0. {
        return;
    }
    let fit_scale = (w / a.screen.width as f32).min(h / a.screen.height as f32);
    let scale = fit_scale.min(1. / a.scale as f32);
    let v = View {
        w,
        h,
        scale,
        button_height: ui.theme().control_height_sm,
    };
    let (iw, ih) = (
        a.screen.width as f32 * scale,
        a.screen.height as f32 * scale,
    );
    let editing = a.text_draft.is_some();
    if !a.saving && ui.take_key(Key::Escape) {
        if editing {
            a.text_draft = None
        } else {
            ui.request_close();
            return;
        }
    }
    let enabled = !editing && !a.saving;
    if enabled && !ui.input().command && ui.input().shift && !a.shift_down {
        a.color_format = match a.color_format {
            CaptureColorFormat::Hex => CaptureColorFormat::Rgb,
            CaptureColorFormat::Rgb => CaptureColorFormat::Hex,
        };
    }
    a.shift_down = ui.input().shift;
    if enabled && a.drag.is_none() {
        if ui.take_key(Key::Undo) {
            history(a, false)
        }
        if ui.take_key(Key::Redo) {
            history(a, true)
        }
    }
    let input = ui.input();
    let mut lens = None;
    if input.cancel {
        a.drag = None;
        a.draft_annotation = None;
    } else if enabled && let Some(pos) = input.pointer {
        let pixel = v.pixel(a, pos);
        let over_bar = a
            .selection
            .is_some_and(|r| dock(&v, r).contains(pos.0, pos.1));
        let inside = pos.0 >= 0. && pos.1 >= 0. && pos.0 < iw && pos.1 < ih;
        if a.drag.is_none() && inside && !over_bar {
            if a.selection.is_none() {
                hover(a, pixel, input.scroll)
            }
            if input.pressed {
                a.error = None;
                begin(a, &v, pos, pixel)
            }
        }
        // Rectangle edges may reach the exclusive image boundary. Samples never do.
        let end = if matches!(a.drag, Some(Drag::Select(_) | Drag::Adjust { .. })) {
            (
                (pos.0 / scale).floor().clamp(0., a.screen.width as f32) as i32,
                (pos.1 / scale).floor().clamp(0., a.screen.height as f32) as i32,
            )
        } else {
            pixel
        };
        drag(a, end, input.released);
        if inside
            && (a.selection.is_none()
                || matches!(a.drag, Some(Drag::Select(_) | Drag::Adjust { .. })))
        {
            let (x, y) = pixel;
            if let Ok(value) = color::sample(&a.base_image, CapturePoint { x, y }, a.color_format) {
                if !input.command && input.text.eq_ignore_ascii_case("c") {
                    match platform::copy_to_clipboard(Some(ui), &value) {
                        Ok(()) => {
                            a.color_notice = Some(Instant::now());
                            ui.request_repaint_after(Duration::from_millis(1250))
                        }
                        Err(e) => a.error = Some(e),
                    }
                }
                lens = Some((pos, value));
            }
        }
    } else if input.released || !input.down {
        a.drag = None;
        a.draft_annotation = None;
    }
    let prefs = (a.color.clone(), a.line_width);
    let mut output = None;
    ui.stack()
        .size(w, h)
        .bg(Color::hex(0x101522))
        .children(|ui| {
            ui.image(&a.base_bitmap).size(iw, ih);
            ui.canvas(w, h).paint(|p| {
                overlay(p, a, &v);
                if let Some((pos, value)) = lens {
                    magnifier(p, a, &v, pos, &value)
                }
            });
            if a.text_draft.is_some() {
                editor(ui, a, &v)
            } else if let Some(r) = a.selection
                && a.drag.is_none()
                && !a.saving
            {
                output = toolbar(ui, a, dock(&v, r), r)
            }
            let copied = a
                .color_notice
                .is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
            if let Some(message) = a.error.as_deref().or(copied.then_some("已复制颜色")) {
                ui.row()
                    .offset(12, 12)
                    .p(8)
                    .rounded(6)
                    .bg(if a.error.is_some() {
                        Color::hex(0xa12531)
                    } else {
                        Color::hex(0x166049)
                    })
                    .children(|ui| {
                        ui.text(message).text_color(Color::hex(0xffffff));
                    });
            }
        });
    // Buttons and the editor can update the scene after the canvas was painted.
    if ui.input().released || editing && a.text_draft.is_none() {
        ui.request_repaint();
    }
    if prefs.0 != a.color || prefs.1 != a.line_width {
        match app
            .settings
            .update_capture_preferences(a.color.clone(), a.line_width)
        {
            Ok(()) => {
                app.public_settings.capture.color.clone_from(&a.color);
                app.public_settings.capture.line_width = a.line_width;
            }
            Err(e) => {
                (a.color, a.line_width) = prefs;
                a.error = Some(format!("无法保存标注偏好：{e}"))
            }
        }
    }
    if let Some(action) = output {
        match capture::output(app, action) {
            Ok(()) => ui.request_close(),
            Err(e) => {
                if let Some(a) = app.capture.active.as_mut() {
                    a.error = Some(e)
                }
            }
        }
    }
}
