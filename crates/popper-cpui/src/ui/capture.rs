use super::capture_bar::{self, tool_button};
use crate::{
    app::PopperApp,
    capture::{
        self, Output,
        annotations::{self, TextDraft, hit_annotation, translate_annotation},
        scene,
        session::{ActiveCapture, CaptureMode, Drag},
    },
    platform,
};
use cpui::{Color, FileDialog, FileDialogOutcome, Font, IconName, Key, Painter, Rect, Ui};
use popper_core::capture::{
    AnnotationPoint, AnnotationTool, CaptureAnnotation, CaptureColorFormat, CapturePoint,
    CaptureRect, CaptureTool, color,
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
            (x / self.scale).round().clamp(0., a.screen.width as f32) as i32,
            (y / self.scale).round().clamp(0., a.screen.height as f32) as i32,
        )
    }
}

fn handle_at(r: Rect, (dx, dy): Pixel) -> (f32, f32) {
    (
        r.x + r.w * (dx + 1) as f32 / 2.,
        r.y + r.h * (dy + 1) as f32 / 2.,
    )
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

fn edge(r: Rect, (x, y): (f32, f32)) -> Option<Pixel> {
    let axis = |d: f32, len: f32| {
        if d.abs().min((len - d).abs()) > 7. {
            0
        } else if d <= len / 2. {
            -1
        } else {
            1
        }
    };
    let h = (axis(x - r.x, r.w), axis(y - r.y, r.h));
    (h != (0, 0) && x >= r.x - 7. && x <= r.x + r.w + 7. && y >= r.y - 7. && y <= r.y + r.h + 7.)
        .then_some(h)
}

fn hit(a: &ActiveCapture, s: f32, (x, y): Pixel) -> Option<&CaptureAnnotation> {
    hit_annotation(&a.annotations.items, s, x as f32 * s, y as f32 * s).map(AsRef::as_ref)
}

fn contains(r: CaptureRect, (x, y): Pixel) -> bool {
    x >= r.x && y >= r.y && x <= r.x + r.width as i32 && y <= r.y + r.height as i32
}
fn begin(a: &mut ActiveCapture, v: &View, pos: (f32, f32), start: Pixel) {
    let moved = false;
    a.drag = Some(
        if let Some(rect) = a.selection
            && let Some(handle) = edge(v.rect(rect), pos)
        {
            Drag::Resize {
                start,
                moved,
                rect,
                handle,
            }
        } else if let Some(rect) = a.selection.filter(|r| contains(*r, start)) {
            let tool = match a.tool {
                CaptureTool::Select => {
                    a.drag = Some(if let Some(original) = hit(a, v.scale, start).cloned() {
                        a.selected_annotation = Some(original.id.clone());
                        Drag::Object {
                            start,
                            moved,
                            original,
                        }
                    } else {
                        a.selected_annotation = None;
                        Drag::Move { start, moved, rect }
                    });
                    return;
                }
                CaptureTool::Text => {
                    a.text_draft = Some(TextDraft {
                        id: uuid::Uuid::new_v4().to_string(),
                        point: point(start),
                        text: String::new(),
                        color: a.color.clone(),
                        width: a.line_width,
                    });
                    return;
                }
                CaptureTool::Arrow => AnnotationTool::Arrow,
                CaptureTool::Rectangle => AnnotationTool::Rectangle,
                CaptureTool::Ellipse => AnnotationTool::Ellipse,
                CaptureTool::Pen => AnnotationTool::Pen,
                CaptureTool::Mosaic => AnnotationTool::Mosaic,
            };
            a.draft_annotation = Some(annotation(a, tool, start, None));
            Drag::Draw { start, moved }
        } else {
            a.selected_annotation = None;
            Drag::Select { start, moved }
        },
    )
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

fn history(a: &mut ActiveCapture, redo: bool) {
    if redo {
        a.annotations.redo();
    } else {
        a.annotations.undo();
    }
    a.selected_annotation = None;
}
fn delete(a: &mut ActiveCapture) {
    if let Some(id) = a.selected_annotation.take() {
        a.annotations.delete_by_id(&id);
    }
}
fn finish_text(a: &mut ActiveCapture) {
    if let Some(t) = a.text_draft.take() {
        a.selected_annotation = a.annotations.finish_text(t);
    }
}
fn adjust(a: &mut ActiveCapture, r: CaptureRect, (dx, dy): Pixel, h: Pixel) {
    let moving = h == (0, 0);
    let (x, width) = adjust_axis(r.x, r.width, a.screen.width, dx, h.0, moving);
    let (y, height) = adjust_axis(r.y, r.height, a.screen.height, dy, h.1, moving);
    a.selection = Some(CaptureRect {
        x,
        y,
        width,
        height,
    })
}

fn drag(a: &mut ActiveCapture, (x, y): Pixel, s: f32, motion_shift: Option<bool>, released: bool) {
    let Some(mut d) = a.drag.take() else { return };
    let (start, moved) = match &mut d {
        Drag::Select { start, moved }
        | Drag::Move { start, moved, .. }
        | Drag::Resize { start, moved, .. }
        | Drag::Draw { start, moved }
        | Drag::Object { start, moved, .. } => (*start, moved),
    };
    let (dx, dy) = (x - start.0, y - start.1);
    *moved |= (dx as f32).hypot(dy as f32) * s > 4.;
    let moved = *moved;
    if moved {
        a.last_click = None;
        if motion_shift == Some(true) {
            a.shift_color_toggle = false
        }
    }
    match &d {
        Drag::Select { .. } if moved => {
            a.selection = Some(CaptureRect {
                x: x.min(start.0),
                y: y.min(start.1),
                width: dx.unsigned_abs(),
                height: dy.unsigned_abs(),
            });
            if released && (dx == 0 || dy == 0) {
                a.selection = None;
                a.hover.reset()
            }
        }
        Drag::Select { .. } if released => {
            // Keep the wheel-selected candidate through small click jitter.
            if !a.hover.current().is_some_and(|c| contains(c.rect, (x, y))) {
                a.hover
                    .update_pointer(a.pointer.clone(), &a.targets, a.screen, (s, s));
            }
            a.selection = Some(
                a.hover
                    .current()
                    .filter(|c| contains(c.rect, (x, y)))
                    .map_or(
                        CaptureRect {
                            x: x.min(a.screen.width as i32 - 1),
                            y: y.min(a.screen.height as i32 - 1),
                            width: 1,
                            height: 1,
                        },
                        |c| c.rect,
                    ),
            )
        }
        Drag::Move { rect, .. } => adjust(a, *rect, (dx, dy), (0, 0)),
        Drag::Resize { rect, handle, .. } => adjust(a, *rect, (dx, dy), *handle),
        Drag::Object { original, .. } if moved => {
            let item = translate_annotation(original, dx as f64, dy as f64);
            if released {
                a.annotations.snapshot();
                a.annotations.replace_by_id(item);
            } else {
                a.draft_annotation = Some(item)
            }
        }
        Drag::Draw { .. } => {
            if let Some(mut item) = a.draft_annotation.take() {
                let pen = matches!(item.tool, AnnotationTool::Pen);
                // A stationary release commits the preview even if Shift was released first.
                if let Some(shift) = motion_shift {
                    if !pen {
                        item.points.truncate(1);
                        item.points.push(annotations::constrained_end(
                            item.tool.clone(),
                            (start.0.into(), start.1.into()),
                            (x.into(), y.into()),
                            shift,
                            (a.screen.width.into(), a.screen.height.into()),
                        ));
                    } else if item.points.len() == 1
                        || item
                            .points
                            .last()
                            .is_some_and(|p| p.x != x as f64 || p.y != y as f64)
                    {
                        item.points.push(point((x, y)));
                    }
                }
                if !released {
                    a.draft_annotation = Some(item)
                } else if moved || pen {
                    a.selected_annotation = Some(item.id.clone());
                    a.annotations.push(item)
                }
            }
        }
        _ => {}
    }
    if released {
        a.draft_annotation = None
    } else {
        a.drag = Some(d)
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
        p.line(from, to, 1., c);
    }
}

fn overlay(p: &mut Painter, a: &ActiveCapture, v: &View) {
    let dark = Color::hex(0x000000).alpha(0.4);
    let accent = Color::hex(0x60a5fa);
    a.annotations.paint_editor(
        p,
        &a.base_image,
        v.scale,
        a.draft_annotation.as_ref(),
        a.text_draft.as_ref(),
    );
    let candidate = a.hover.current().or_else(|| a.hover.candidates().first());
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
            p.rect(Rect::new(x - 3.5, y - 3.5, 7., 7.), accent);
            p.rect(Rect::new(x - 2.5, y - 2.5, 5., 5.), Color::hex(0xffffff));
        }
    }
    if a.text_draft.is_none()
        && let Some(id) = &a.selected_annotation
        && let Some(b) = a
            .annotations
            .selected_bounds(id, a.draft_annotation.as_ref(), v.scale)
    {
        let c = Color::hex(0xf5c35a);
        for y in [b.y, b.y + b.h] {
            for i in (0..b.w.ceil() as usize).step_by(6) {
                let x = b.x + i as f32;
                p.line((x, y), ((x + 3.).min(b.x + b.w), y), 1., c)
            }
        }
        for x in [b.x, b.x + b.w] {
            for i in (0..b.h.ceil() as usize).step_by(6) {
                let y = b.y + i as f32;
                p.line((x, y), (x, (y + 3.).min(b.y + b.h)), 1., c)
            }
        }
    }
    let mut label = format!("{} × {}", area.width, area.height);
    if a.selection.is_none()
        && let Some(c) = candidate.filter(|c| !c.label.is_empty())
    {
        label.push_str(" · ");
        label.push_str(&c.label);
        if p.measure(Font::ui(12.), &label) > 346. {
            let mut fit = String::new();
            for ch in label.chars() {
                fit.push(ch);
                if p.measure(Font::ui(12.), &fit) + p.measure(Font::ui(12.), "…") > 346. {
                    fit.pop();
                    break;
                }
            }
            fit.push('…');
            label = fit;
        }
    }
    let label_font = Font::mono(12.);
    let width = p.measure(label_font, &label) + 14.;
    let x = r.x.clamp(4., (v.w - width - 4.).max(4.));
    let y = (r.y - 28.).max(4.);
    p.rounded(
        Rect::new(x, y, width, 24.),
        4.,
        Color::hex(0x171b25).alpha(0.93),
    );
    p.text(label_font, (x + 7., y + 4.), label, Color::hex(0xf4f6fa));
}

fn lens_active(a: &ActiveCapture) -> bool {
    !a.saving
        && a.text_draft.is_none()
        && (a.selection.is_none()
            || matches!(a.drag, Some(Drag::Select { .. } | Drag::Resize { .. })))
}
fn sample_point(a: &ActiveCapture) -> CapturePoint {
    CapturePoint {
        x: a.pointer.x.clamp(0, a.screen.width as i32 - 1),
        y: a.pointer.y.clamp(0, a.screen.height as i32 - 1),
    }
}
fn magnifier(ui: &mut Ui, a: &mut ActiveCapture, v: &View) {
    let CapturePoint { x: px, y: py } = sample_point(a);
    let place = |at: i32, size: f32, gap: f32, limit: f32| {
        let pos = at as f32 * v.scale;
        (if pos < limit / 2. {
            pos + gap
        } else {
            pos - gap - size
        })
        .clamp(8., (limit - size - 8.).max(8.))
    };
    let (x, y) = (
        place(a.pointer.x, 130., 24., v.w),
        place(a.pointer.y, 226., 28., v.h),
    );
    if a.magnifier_cache
        .as_ref()
        .is_none_or(|(at, _)| *at != (px, py))
    {
        let img = image::RgbaImage::from_fn(130, 130, |i, j| {
            if j < 9
                && (i < 9 || i >= 121)
                && (i as f32 + 0.5 - 9.)
                    .abs()
                    .min((i as f32 + 0.5 - 121.).abs())
                    .hypot(8.5 - j as f32)
                    > 9.
            {
                return image::Rgba([0; 4]);
            }
            let sample = |p: i32, n: u32| (p + (n as i32 - 64).div_euclid(3)) as u32;
            a.base_image
                .get_pixel_checked(sample(px, i), sample(py, j))
                .copied()
                .unwrap_or(image::Rgba([37, 41, 47, 255]))
        });
        a.magnifier_cache = scene::rgba_to_bitmap(&img).ok().map(|b| ((px, py), b))
    }
    ui.row()
        .offset(x, y)
        .size(130., 226.)
        .rounded(9)
        .bg(Color::hex(0x25292f))
        .shadow(8, 2, Color::hex(0).alpha(0.2))
        .children(|_| {});
    if let Some((_, bitmap)) = &a.magnifier_cache {
        ui.image(bitmap).offset(x, y).size(130., 130.);
    }
    let value = color::sample(&a.base_image, CapturePoint { x: px, y: py }, a.color_format)
        .unwrap_or_default();
    ui.canvas(v.w, v.h).pointer_events_none().paint(|p| {
        let green = Color::hex(0x14c36e);
        p.line((x + 65.5, y), (x + 65.5, y + 130.), 1., green);
        p.line((x, y + 65.5), (x + 130., y + 65.5), 1., green);
        p.rounded(
            Rect::new(x, y + 130., 130., 96.),
            cpui::Corners {
                bottom_left: 9.,
                bottom_right: 9.,
                ..cpui::Corners::all(0.)
            },
            Color::hex(0xfafafa),
        );
        p.rect(Rect::new(x, y + 130., 130., 1.), Color::hex(0xc5c5c5));
        for (i, (label, val)) in [
            ("坐标", format!("{}, {}", a.screen.x + px, a.screen.y + py)),
            ("色值", value),
        ]
        .into_iter()
        .enumerate()
        {
            let font = Font::ui(12.);
            let mono = Font::mono(12.);
            let c = Color::hex(0x171717);
            let top = y + 138. + 19. * i as f32;
            p.text(font, (x + 9., top), label, c);
            p.text(mono, (x + 121. - p.measure(mono, &val), top), val, c)
        }
        for (i, label) in [
            if cfg!(target_os = "macos") {
                "⌘C 复制色值"
            } else {
                "Ctrl+C 复制色值"
            },
            "Shift 切换 RGB/HEX",
        ]
            .into_iter()
            .enumerate()
        {
            let font = Font::ui(12.);
            p.text(
                font,
                (
                    x + 65. - p.measure(font, label) / 2.,
                    y + 178. + 21. * i as f32,
                ),
                label,
                Color::hex(0x525866),
            )
        }
    });
}
// CaptureMouseIcon uses a 26-unit viewBox centred in a 24px viewport.
fn mouse_icon(p: &mut Painter, left: f32, top: f32, scroll: i32, c: Color) {
    use cpui::{FillRule, LineCap, LineJoin, Path, StrokeStyle};
    let scale = if scroll == 0 { 22. / 24. } else { 24. / 26. };
    let x = |u: f32| {
        left + if scroll == 0 {
            11. + (u - 12.) * scale
        } else {
            15. + (u - 16.) * scale
        }
    };
    let y = |u: f32| top + 12. + (u - 13.) * scale;
    let stroke = StrokeStyle::new(1.4 * scale)
        .cap(LineCap::Round)
        .join(LineJoin::Round);
    let mut body = Path::new();
    body.rounded_rect(
        Rect::new(x(4.), y(1.), 16. * scale, 24. * scale),
        8. * scale,
    );
    if scroll == 0 {
        let mut fill = Path::new();
        fill.move_to(x(12.), y(2.))
            .arc(
                (x(12.), y(9.)),
                7. * scale,
                -std::f32::consts::FRAC_PI_2,
                0.,
            )
            .line_to(x(19.), y(11.))
            .line_to(x(12.), y(11.))
            .close();
        p.fill_path(&fill, FillRule::NonZero, c);
        body.move_to(x(4.), y(11.))
            .line_to(x(20.), y(11.))
            .move_to(x(12.), y(1.))
            .line_to(x(12.), y(11.));
    } else {
        let mut wheel = Path::new();
        wheel.move_to(x(12.), y(5.)).line_to(x(12.), y(10.));
        p.stroke_path(&wheel, StrokeStyle::new(2.5 * scale).cap(LineCap::Round), c);
        let (base, tip) = if scroll < 0 { (10., 7.) } else { (16., 19.) };
        let mut arrow = Path::new();
        arrow
            .move_to(x(24.), y(base))
            .line_to(x(27.), y(tip))
            .line_to(x(30.), y(base))
            .move_to(x(27.), y(7.))
            .line_to(x(27.), y(19.));
        p.stroke_path(&arrow, stroke, c);
    }
    p.stroke_path(&body, stroke, c.alpha(0.7));
}
fn help(p: &mut Painter, a: &ActiveCapture, v: &View) {
    let mut rows = vec![];
    if a.selection.is_none() {
        rows.extend([
            ("方向键 / WASD", "鼠标移动 1 像素"),
            ("wheel", "切换控件层级"),
            ("Esc", "退出截图"),
        ])
    } else {
        rows.extend([
            (
                if cfg!(target_os = "macos") {
                    "⌘ + 方向键"
                } else {
                    "Ctrl + 方向键"
                },
                "向对应方向扩大选区 1 像素",
            ),
            ("Shift + 方向键", "从对应方向缩小选区 1 像素"),
        ]);
        if a.tool == CaptureTool::Select {
            if a.annotations.items.iter().any(|i| i.text.is_some()) {
                rows.push(("双击文字", "再次编辑标注文字"))
            }
        } else {
            rows.push(("滚轮", "调整标注线宽"));
            if !matches!(a.tool, CaptureTool::Text | CaptureTool::Pen) {
                rows.push((
                    "Shift + 拖动",
                    if a.tool == CaptureTool::Arrow {
                        "按 45° 间隔约束箭头方向"
                    } else {
                        "绘制时保持宽高相等"
                    },
                ))
            }
        }
        if a.tool != CaptureTool::Select || a.selected_annotation.is_some() {
            rows.push(("右键", "结束标注，返回选区模式"))
        }
    }
    let h = 20. + 32. * rows.len() as f32;
    let (key_right, width) = if a.selection.is_some() {
        (162., 364.)
    } else {
        (144., 268.)
    };
    let r = Rect::new(24., v.h - h - 24., width, h);
    if r.contains(a.pointer.x as f32 * v.scale, a.pointer.y as f32 * v.scale)
        || a.selection.is_some_and(|rect| {
            let b = v.rect(rect);
            b.x <= r.x + r.w + 16. && b.y + b.h >= r.y - 16. && b.y <= v.h - 8. && b.x + b.w >= 8.
        })
    {
        return;
    }
    p.rounded(r, 6., Color::hex(0x181818).alpha(0.85));
    let mut border = cpui::Path::new();
    border.rounded_rect(Rect::new(r.x + 0.5, r.y + 0.5, r.w - 1., r.h - 1.), 5.5);
    p.stroke_path(
        &border,
        cpui::StrokeStyle::new(1.),
        Color::hex(0xffffff).alpha(0.13),
    );
    let c = Color::hex(0xf5f5f5);
    let font = Font::ui(13.);
    for (i, (key, label)) in rows.into_iter().enumerate() {
        let y = r.y + 15. + 32. * i as f32;
        p.text(font, (key_right + 14., y + 2.), label, c);
        let mut x = key_right;
        let key = match key {
            "wheel" | "Esc" => {
                let wheel = key == "wheel";
                x -= if wheel { 30. } else { 22. };
                mouse_icon(p, x, y - 1., if wheel { 1 } else { 0 }, c);
                x -= p.measure(font, "／") + 3.;
                p.text(font, (x, y + 2.), "／", c);
                x -= 3.;
                if wheel {
                    mouse_icon(p, x - 30., y - 1., -1, c);
                    continue;
                }
                "Esc"
            }
            _ => key,
        };
        for part in key.split(' ').rev() {
            let width = p.measure(font, part);
            let w = if part == "+" {
                width
            } else {
                (width + 8.).max(21.)
            };
            x -= w;
            if part != "+" {
                let mut path = cpui::Path::new();
                path.rounded_rect(Rect::new(x + 0.5, y + 0.5, w - 1., 20.), 1.);
                p.stroke_path(&path, cpui::StrokeStyle::new(1.), c.alpha(0.65))
            }
            p.text(font, (x + (w - width) / 2., y + 2.), part, c);
            x -= 3.
        }
    }
}
fn save(ui: &mut Ui) {
    ui.show_file_dialog(
        SAVE,
        FileDialog::save_file()
            .title("保存截图")
            .file_name("Popper-capture.png")
            .filter("PNG 图片", &["png"]),
    );
}
fn dock(v: &View, selection: CaptureRect, _selected: bool) -> Rect {
    let r = v.rect(selection);
    // Keep all 21 button slots fixed so selecting an annotation never shifts the toolbar.
    let w = 8. + 21. * 28. + 21. * 2. + 5.;
    Rect::new(
        r.x.clamp(12., (v.w - w - 12.).max(12.))
            .min((v.w - w).max(0.)),
        if r.y + r.h + 66. < v.h {
            r.y + r.h + 12.
        } else {
            (r.y - 62.).max(12.)
        },
        w,
        36.,
    )
}
fn palette(v: &View, r: Rect) -> Rect {
    let w = 354.;
    let x = (r.x + (r.w - w) / 2.).clamp(8., (v.w - w - 8.).max(8.));
    Rect::new(
        x,
        if r.y >= 42. {
            r.y - 42.
        } else {
            r.y + r.h + 6.
        },
        w,
        36.,
    )
}
fn over_toolbar(a: &ActiveCapture, v: &View, (x, y): (f32, f32)) -> bool {
    a.selection.is_some_and(|r| {
        let bar = dock(v, r, a.selected_annotation.is_some());
        bar.contains(x, y) || a.color_picker_open && palette(v, bar).contains(x, y)
    })
}
fn toolbar(ui: &mut Ui, a: &mut ActiveCapture, v: &View, selection: CaptureRect) -> Option<Output> {
    use IconName as I;
    let selected = a.selected_annotation.is_some();
    let r = dock(v, selection, selected);
    let mut out = None;
    let mut cancel = false;
    let mut saving = false;
    let bar_theme = capture_bar::theme(&ui.theme());
    let (sc_undo, sc_redo, sc_save, sc_pin, sc_copy) = if cfg!(target_os = "macos") {
        ("撤销 ⌘Z", "重做 ⇧⌘Z", "保存 ⌘S", "贴图 ⌘T", "复制 Enter / ⌘C")
    } else {
        (
            "撤销 Ctrl+Z",
            "重做 Ctrl+Y",
            "保存 Ctrl+S",
            "贴图 Ctrl+T",
            "复制 Enter / Ctrl+C",
        )
    };
    ui.with_theme(bar_theme, |ui| {
        ui.row()
            .offset(r.x, r.y)
            .size(r.w, r.h)
            .rounded(10)
            .shadow(10, 2, Color::hex(0).alpha(0.2))
            .children(|_| {});
        capture_bar::surface(ui, r, |ui| {
            for (tool, icon, name) in capture_bar::ANNOTATION_TOOLS {
                if tool_button(ui, Some(icon), name, a.tool == tool, false, None, None) {
                    a.tool = tool;
                    a.selected_annotation = None
                }
            }
            let toggle = tool_button(
                ui,
                None,
                "标注颜色",
                a.color_picker_open,
                false,
                Some(scene::to_cpui_color(scene::parse_hex_color(&a.color))),
                None,
            );
            capture_bar::line_width(
                ui,
                &mut a.line_width,
                a.drag.is_some(),
                Rect::new(r.x + 244., r.y + 4., 88., 28.),
            );
            if toggle {
                a.color_picker_open = !a.color_picker_open;
            }
            let mut action = |icon, name, disabled| {
                tool_button(ui, Some(icon), name, false, disabled, None, None)
            };
            if action(I::Undo, sc_undo, !a.annotations.can_undo()) {
                history(a, false)
            }
            if action(I::Redo, sc_redo, !a.annotations.can_redo()) {
                history(a, true)
            }
            if action(I::Trash, "删除标注", !selected) && selected {
                delete(a)
            }
            capture_bar::divider(ui);
            let mut action = |icon, name, disabled| {
                tool_button(ui, Some(icon), name, false, disabled, None, None)
            };
            let dirty = !a.annotations.is_empty();
            if action(
                I::ChevronUpDown,
                if dirty {
                    "已有标注，无法开始滚动截图"
                } else {
                    "滚动截图"
                },
                dirty || selection.width < 32 || selection.height < 96,
            ) {
                a.mode = CaptureMode::Scrolling
            }
            if action(
                I::Video,
                if dirty {
                    "已有标注，无法开始区域录屏"
                } else {
                    "区域录屏"
                },
                dirty || selection.width < 32 || selection.height < 32,
            ) {
                a.mode = CaptureMode::Recording
            }
            saving = action(I::Download, sc_save, false);
            if action(I::Pin, sc_pin, false) {
                out = Some(Output::Pin)
            }
            if action(I::MessageSquare, "问 AI", false) {
                out = Some(Output::Ask)
            }
            if capture_bar::primary_tool_button(ui, I::Copy, sc_copy, false) {
                out = Some(Output::Copy)
            }
            cancel = tool_button(ui, Some(I::Close), "取消 Esc", false, false, None, None);
        });
        if a.color_picker_open {
            capture_bar::surface(ui, palette(v, r), |ui| {
                if capture_bar::palette_contents(ui, &mut a.color, &mut a.color_hex_draft) {
                    a.color_picker_open = false;
                }
            });
        }
    });
    if cancel {
        request_cancel(ui, a);
    }
    if saving {
        a.saving = true
    }
    out
}
fn editor(ui: &mut Ui, a: &mut ActiveCapture, v: &View, already_open: bool) {
    let Some(t) = &mut a.text_draft else { return };
    let w = (v.w * 0.9).min(310.);
    let h = 152.;
    let x = (t.point.x as f32 * v.scale).clamp(8., (v.w - w - 8.).max(8.));
    let y = (t.point.y as f32 * v.scale).clamp(8., (v.h - h - 8.).max(8.));
    if capture_bar::text_editor(ui, t, Rect::new(x, y, w, h), already_open) {
        finish_text(a)
    }
}
fn step(a: &mut ActiveCapture, dx: i32, dy: i32) {
    #[cfg(windows)]
    if !a.demo {
        match popper_core::capture::platform::move_pointer(a.screen, dx, dy) {
            Ok(p) => a.pointer = p,
            Err(e) => a.error = Some(e),
        }
        return;
    }
    a.pointer.x = (a.pointer.x + dx).clamp(0, a.screen.width as i32 - 1);
    a.pointer.y = (a.pointer.y + dy).clamp(0, a.screen.height as i32 - 1);
}
fn cursor(a: &ActiveCapture, v: &View, pos: (f32, f32)) -> cpui::CursorIcon {
    use cpui::CursorIcon::*;
    let h = match &a.drag {
        Some(Drag::Resize { handle, .. }) => Some(*handle),
        Some(Drag::Move { .. } | Drag::Object { .. }) => return Move,
        Some(_) => return Crosshair,
        None => a.selection.and_then(|r| edge(v.rect(r), pos)),
    };
    match h {
        Some((0, _)) => ResizeVertical,
        Some((_, 0)) => ResizeHorizontal,
        Some((x, y)) if x == y => ResizeNwse,
        Some(_) => ResizeNesw,
        None if a.selection.is_none() => Crosshair,
        None if !contains(a.selection.unwrap(), (a.pointer.x, a.pointer.y)) => Default,
        None => match a.tool {
            CaptureTool::Select => Move,
            CaptureTool::Text => Text,
            _ => Crosshair,
        },
    }
}
const CONFIRM_DISCARD_KEY: &str = "capture-confirm-discard";

fn request_cancel(ui: &mut Ui, a: &mut ActiveCapture) {
    if a.text_draft.is_some() {
        a.text_draft = None;
        a.shift_color_toggle = false;
    } else if a.color_picker_open {
        a.color_picker_open = false;
    } else if a.selected_annotation.is_some() || a.tool != CaptureTool::Select {
        a.selected_annotation = None;
        a.tool = CaptureTool::Select;
    } else if !a.annotations.is_empty()
        && !ui.local_mut(CONFIRM_DISCARD_KEY, || false, |armed| {
            std::mem::replace(armed, true)
        })
    {
        a.error = Some("已有标注，再次按 Esc 或右键将放弃此次截图".into());
    } else {
        ui.local_mut(CONFIRM_DISCARD_KEY, || false, |armed| *armed = false);
        ui.request_close();
    }
}

fn interact(ui: &mut Ui, a: &mut ActiveCapture, v: &View) -> Option<Output> {
    use cpui::{
        KeyCode::{Char, Named},
        Mods, Shortcut,
    };
    const PENDING: &str = "capture-pending-right-close";
    if ui.local(PENDING, || false) {
        if capture::surface::secondary_button_down() {
            ui.request_repaint_after(Duration::from_millis(8));
        } else {
            ui.local_mut(PENDING, || false, |pending| *pending = false);
            ui.request_close();
        }
        return None;
    }
    if ui.input().preedit.is_empty()
        && (ui.take_key(Key::Escape)
            || ui
                .input()
                .shortcuts
                .iter()
                .any(|k| k.key == Named(Key::Escape)))
    {
        request_cancel(ui, a);
        return None;
    }
    if a.saving {
        return None;
    }
    if ui.input().pressed && !ui.input().secondary && !ui.input().cancel {
        ui.local_mut(CONFIRM_DISCARD_KEY, || false, |armed| *armed = false);
    }
    let error_rect = ui.local("capture-error", || None::<Rect>);
    let i = ui.input();
    let pos = i.pointer;
    let shift = i.shift;
    let changed = pos != a.last_pointer;
    a.last_pointer = pos;
    if changed && let Some(pos) = pos {
        let (x, y) = v.pixel(a, pos);
        a.pointer = CapturePoint { x, y }
    }
    if i.secondary && a.color_picker_open {
        a.color_picker_open = false;
        return None;
    }
    if i.cancel || i.secondary {
        a.shift_color_toggle = false;
        a.drag = None;
        a.draft_annotation = None;
        a.last_click = None;
        a.color_picker_open = false;
        if i.secondary {
            if a.text_draft.is_some()
                || a.selected_annotation.is_some()
                || a.tool != CaptureTool::Select
            {
                finish_text(a);
                a.selected_annotation = None;
                a.tool = CaptureTool::Select;
            } else if !a.annotations.is_empty()
                && !ui.local_mut(CONFIRM_DISCARD_KEY, || false, |armed| {
                    std::mem::replace(armed, true)
                })
            {
                a.error = Some("已有标注，再次右键或按 Esc 将放弃此次截图".into());
            } else if capture::surface::secondary_button_down() {
                ui.local_mut(PENDING, || false, |pending| *pending = true);
                ui.request_repaint_after(Duration::from_millis(8));
            } else {
                ui.local_mut(CONFIRM_DISCARD_KEY, || false, |armed| *armed = false);
                ui.request_close()
            }
        }
        return None;
    }
    if a.text_draft.is_some() {
        a.shift_down = shift;
        a.shift_color_toggle = false;
        return None;
    }
    // CPUI exposes Alt on shortcuts only, not on standalone modifier changes.
    #[cfg(windows)]
    let alt = {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
        unsafe { GetAsyncKeyState(VK_MENU.0.into()) < 0 }
    };
    #[cfg(not(windows))]
    let alt = i.shortcuts.iter().any(|key| key.mods.alt);
    if shift && !a.shift_down {
        a.shift_color_toggle = lens_active(a) && !i.command && !alt
    }
    if !i.keys.is_empty()
        || !i.shortcuts.is_empty()
        || !i.text.is_empty()
        || i.pressed
        || i.scroll != 0.
        || i.command
        || alt
        || changed && a.drag.is_some()
    {
        a.shift_color_toggle = false
    }
    if !shift && a.shift_down && a.shift_color_toggle && lens_active(a) {
        a.color_format = match a.color_format {
            CaptureColorFormat::Hex => CaptureColorFormat::Rgb,
            CaptureColorFormat::Rgb => CaptureColorFormat::Hex,
        };
        a.shift_color_toggle = false
    }
    a.shift_down = shift;
    let mut out = None;
    let mut copy = false;
    let mut enter = false;
    let mut pin = false;
    let mut saving = false;
    // cpui reports the same physical event as a shortcut and an editing key.
    let mut fallback = Vec::new();
    if a.color_picker_open && (!i.keys.is_empty() || !i.shortcuts.is_empty() || !i.text.is_empty())
    {
        return None;
    }
    if i.shortcuts.is_empty() {
        let mods = Mods {
            ctrl: i.command && !cfg!(target_os = "macos"),
            cmd: i.command && cfg!(target_os = "macos"),
            shift,
            ..Default::default()
        };
        fallback.extend(i.keys.iter().map(|&key| Shortcut {
            key: Named(key),
            mods,
        }));
        if i.preedit.is_empty() && !i.command && !shift {
            fallback.extend(i.text.chars().map(|ch| Shortcut {
                key: Char(ch.to_ascii_lowercase()),
                mods,
            }));
        }
    }
    let events = if i.shortcuts.is_empty() {
        &fallback
    } else {
        &i.shortcuts
    };
    let mut stepped = false;
    for &Shortcut { key, mods } in events {
        if mods.alt {
            continue;
        }
        let cmd = if cfg!(target_os = "macos") {
            mods.cmd && !mods.ctrl
        } else {
            mods.ctrl && !mods.cmd
        };
        let ctrl = cmd || matches!(key, Named(Key::WordLeft | Key::WordRight));
        let plain = !ctrl && !mods.shift;
        let dir = match key {
            Named(Key::Left | Key::WordLeft) => (-1, 0),
            Named(Key::Right | Key::WordRight) => (1, 0),
            Named(Key::Up) => (0, -1),
            Named(Key::Down) => (0, 1),
            Char('w' | 'a' | 's' | 'd') if plain && i.preedit.is_empty() => match key {
                Char('w') => (0, -1),
                Char('s') => (0, 1),
                Char('a') => (-1, 0),
                _ => (1, 0),
            },
            _ => {
                match key {
                    Named(Key::Enter) if plain => enter = true,
                    Char('c') if ctrl && !mods.shift => copy = true,
                    Named(Key::Copy) if !mods.shift => copy = true,
                    Char('t') if ctrl && !mods.shift => pin = true,
                    Char('s') if ctrl && !mods.shift => saving = true,
                    _ if a.drag.is_some() => {}
                    Char('z') if ctrl => history(a, mods.shift),
                    Char('y') if ctrl && !mods.shift => history(a, true),
                    Named(Key::Undo) => history(a, mods.shift),
                    Named(Key::Redo) => history(a, true),
                    Named(Key::Backspace | Key::Delete) if plain => delete(a),
                    _ => {}
                }
                continue;
            }
        };
        let (dx, dy) = dir;
        if plain {
            stepped = true;
            step(a, dx, dy);
            drag(a, (a.pointer.x, a.pointer.y), v.scale, Some(false), false)
        } else if let Some(r) = a.selection {
            let sign = if mods.shift { -1 } else { 1 };
            adjust(a, r, (dx * sign, dy * sign), dir)
        }
    }
    let sample_color = copy && lens_active(a);
    let pixel = (a.pointer.x, a.pointer.y);
    let logical = (pixel.0 as f32 * v.scale, pixel.1 as f32 * v.scale);
    let pos = if a.demo {
        logical
    } else {
        pos.unwrap_or(logical)
    };
    let over = a.drag.is_none()
        && (over_toolbar(a, v, pos)
            || a.error.is_some() && error_rect.is_some_and(|r| r.contains(pos.0, pos.1)));
    if !over {
        if a.drag.is_none() && a.selection.is_none() {
            a.hover
                .update_pointer(a.pointer.clone(), &a.targets, a.screen, (v.scale, v.scale));
            if i.scroll != 0. {
                a.hover.cycle(if i.scroll < 0. { 1 } else { -1 })
            }
        } else if i.scroll != 0. && a.selection.is_some() && a.tool != CaptureTool::Select {
            a.line_width =
                (a.line_width as i32 + if i.scroll < 0. { 1 } else { -1 }).clamp(1, 32) as u8
        }
        if i.pressed
            && pos.0 >= 0.
            && pos.1 >= 0.
            && pos.0 < a.screen.width as f32 * v.scale
            && pos.1 < a.screen.height as f32 * v.scale
        {
            a.error = None;
            a.color_picker_open = false;
            let double = a.selection.is_some()
                && a.last_click.take().is_some_and(|(t, p)| {
                    t.elapsed() <= Duration::from_millis(400)
                        && (p.0 - pos.0).hypot(p.1 - pos.1) <= 6.
                });
            if double {
                if let Some(item) =
                    hit(a, v.scale, pixel).filter(|item| matches!(item.tool, AnnotationTool::Text))
                {
                    a.text_draft = Some(TextDraft::edit(item));
                } else {
                    out = Some(Output::Copy)
                }
            } else {
                a.last_click = Some((Instant::now(), pos));
                begin(a, v, logical, pixel)
            }
        }
        let motion = (changed && !stepped) || i.pressed;
        if motion || i.released {
            drag(a, pixel, v.scale, motion.then_some(shift), i.released);
        }
    } else if i.pressed {
        a.last_click = None
    }
    ui.set_cursor(if over {
        cpui::CursorIcon::Default
    } else {
        cursor(a, v, logical)
    });
    if sample_color {
        match color::sample(&a.base_image, sample_point(a), a.color_format)
            .and_then(|value| platform::copy_to_clipboard(Some(ui), &value))
        {
            Ok(()) => ui.request_close(),
            Err(e) => a.error = Some(e),
        }
    } else if a.selection.is_some()
        && a.text_draft.is_none()
        && !matches!(a.drag, Some(Drag::Draw { .. } | Drag::Object { .. }))
    {
        if enter || copy {
            out = Some(Output::Copy)
        }
        if pin {
            out = Some(Output::Pin)
        }
        if saving {
            a.saving = true
        }
    }
    out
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

pub(crate) fn flush_capture_preferences(app: &mut PopperApp) {
    let Some(a) = app.capture.active.as_mut() else {
        return;
    };
    let Some((color, width, _)) = a.pending_prefs.take() else {
        return;
    };
    match app
        .settings
        .update_capture_preferences(color.clone(), width)
    {
        Ok(()) => {
            app.public_settings.capture.color = color;
            app.public_settings.capture.line_width = width;
        }
        Err(e) => a.error = Some(format!("无法保存标注偏好：{e}")),
    }
}

pub(crate) fn show(ui: &mut Ui, app: &mut PopperApp) {
    save_result(ui, app);
    let Some(a) = app.capture.active.as_mut() else {
        return;
    };
    let blurred = !a.demo
        && !a.saving
        && a.annotations.is_empty()
        && a.selection.is_none()
        && a.text_draft.is_none()
        && a.mode == CaptureMode::Frozen
        && !capture::surface::is_foreground(ui);
    let elapsed = ui.local_mut(
        "capture-blur",
        || None::<Instant>,
        |since| {
            if blurred {
                Some(since.get_or_insert_with(Instant::now).elapsed())
            } else {
                *since = None;
                None
            }
        },
    );
    if let Some(elapsed) = elapsed {
        a.shift_color_toggle = false;
        if elapsed >= Duration::from_millis(120) {
            ui.request_close();
            return;
        }
        ui.request_repaint_after(Duration::from_millis(60));
    }
    let (w, h) = ui.window_size();
    if w <= 0. || h <= 0. {
        return;
    }
    let fit_scale = (w / a.screen.width as f32).min(h / a.screen.height as f32);
    let scale = fit_scale.min(1. / a.scale as f32);
    let v = View { w, h, scale };
    let (iw, ih) = (
        a.screen.width as f32 * scale,
        a.screen.height as f32 * scale,
    );
    let editing = a.text_draft.is_some();
    let was_saving = a.saving;
    let prefs = (a.color.clone(), a.line_width);
    let mut output = if blurred { None } else { interact(ui, a, &v) };
    if output.is_some() || a.saving {
        a.drag = None;
        a.draft_annotation = None;
    }
    let mut error_rect = None;
    // Stack anchors every full-screen canvas at the same top-left origin.
    ui.stack()
        .size(w, h)
        .bg(Color::hex(0x101522))
        .children_with_response(|ui| {
            ui.image(&a.base_bitmap).size(iw, ih);
            ui.canvas(w, h).pointer_events_none().paint(|p| {
                overlay(p, a, &v);
                if !a.saving && a.text_draft.is_none() {
                    help(p, a, &v)
                }
            });
            // Leaving this tiny hit target wakes CPUI on motion without polling.
            if let Some((x, y)) = ui.input().pointer
                && !a.saving
                && a.text_draft.is_none()
                && !over_toolbar(a, &v, (x, y))
            {
                ui.row()
                    .offset((x - 0.25).max(0.), (y - 0.25).max(0.))
                    .size(0.5, 0.5)
                    .children(|ui| {
                        ui.canvas(0.5, 0.5).paint(|_| {});
                    });
            }
            if lens_active(a) {
                magnifier(ui, a, &v)
            }
            if a.text_draft.is_some() {
                editor(ui, a, &v, editing)
            } else if let Some(r) = a.selection
                && !matches!(
                    a.drag,
                    Some(Drag::Select { .. } | Drag::Resize { .. } | Drag::Move { .. })
                )
                && !a.saving
            {
                output = ui
                    .key("capture-toolbar", |ui| toolbar(ui, a, &v, r))
                    .or(output.take())
            }
            if a.saving {
                ui.row()
                    .offset(0., h - 60.)
                    .w(w)
                    .justify_center()
                    .children(|ui| {
                        ui.row()
                            .px(18)
                            .py(10)
                            .rounded(8)
                            .border(1, Color::hex(0xffffff).alpha(0.13))
                            .bg(Color::hex(0x171b25).alpha(0.92))
                            .children(|ui| {
                                ui.text("正在处理图片…")
                                    .text_size(13)
                                    .text_color(Color::hex(0xf5f5f5));
                            });
                    });
            }
            if let Some(message) = a.error.as_deref() {
                let mut close = false;
                ui.row()
                    .offset(0., 20.)
                    .w(w)
                    .justify_center()
                    .children(|ui| {
                        let (_, response) = ui
                            .row()
                            .px(14)
                            .py(10)
                            .gap(12)
                            .items_center()
                            .rounded(8)
                            .text_color(Color::hex(0xffffff))
                            .bg(Color::hex(0x7f2833))
                            .children_with_response(|ui| {
                                ui.text(message).text_color(Color::hex(0xffffff));
                                close = ui
                                    .button("关闭错误提示")
                                    .icon(IconName::Close)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .w(22)
                                    .tooltip("关闭错误提示")
                                    .clicked();
                            });
                        error_rect = Some(response.rect());
                    });
                if close {
                    a.error = None;
                }
            }
        });
    ui.local_mut("capture-error", || None, |rect| *rect = error_rect);
    // Buttons and the editor can update the scene after the canvas was painted.
    if ui.input().released || editing && a.text_draft.is_none() {
        ui.request_repaint();
    }
    if prefs.0 != a.color || prefs.1 != a.line_width {
        a.pending_prefs = Some((a.color.clone(), a.line_width, Instant::now()));
    }
    let open_save = a.saving && !was_saving;
    if let Some((_, _, changed)) = &a.pending_prefs {
        let remaining = Duration::from_millis(250).saturating_sub(changed.elapsed());
        if remaining.is_zero() || output.is_some() || open_save || a.mode != CaptureMode::Frozen {
            flush_capture_preferences(app);
            ui.request_repaint();
        } else {
            ui.request_repaint_after(remaining);
        }
    }
    if open_save {
        save(ui);
    }
    if let Some(action) = output {
        match capture::output(ui, app, action) {
            Ok(()) => ui.request_close(),
            Err(e) => {
                if let Some(a) = app.capture.active.as_mut() {
                    a.error = Some(e)
                }
            }
        }
    }
}
