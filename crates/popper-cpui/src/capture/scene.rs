use cpui::{Bitmap, Color, Font, Painter, Path, Rect};
use image::{ImageEncoder, Pixel, Rgba, RgbaImage};
use popper_core::capture::{AnnotationTool, CaptureAnnotation, CaptureRect};
use std::f32::consts::{FRAC_PI_6, TAU};

pub fn parse_hex_color(hex: &str) -> [u8; 4] {
    let value = hex.trim().trim_start_matches('#');
    if value.len() == 6
        && let Ok(rgb) = u32::from_str_radix(value, 16)
    {
        let [_, r, g, b] = rgb.to_be_bytes();
        return [r, g, b, 255];
    }
    [255, 69, 69, 255]
}

pub fn to_cpui_color([r, g, b, a]: [u8; 4]) -> Color {
    Color::hex(u32::from_be_bytes([0, r, g, b])).alpha(a as f32 / 255.)
}

pub fn rgba_to_bitmap(img: &RgbaImage) -> Result<Bitmap, String> {
    Bitmap::from_rgba(img.width(), img.height(), img.as_raw().as_slice())
        .ok_or_else(|| "截图位图尺寸无效".into())
}

pub fn crop_rgba(img: &RgbaImage, rect: CaptureRect) -> Result<RgbaImage, String> {
    if !rect.valid_within(img.width(), img.height()) {
        return Err("截图选区超出图像范围".into());
    }
    Ok(
        image::imageops::crop_imm(img, rect.x as u32, rect.y as u32, rect.width, rect.height)
            .to_image(),
    )
}

pub fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    if img.width() == 0 || img.height() == 0 {
        return Err("无法编码空图像".into());
    }
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

type Point = (f32, f32);

enum Primitive<'a> {
    Line(Point, Point),
    Head(Point, Point, Point),
    Text(Point, f32, &'a str),
    Block(u32, u32, u32, u32),
}

// Geometry stays in physical image pixels until it reaches the preview painter.
fn primitives(item: &CaptureAnnotation, bounds: (u32, u32), mut emit: impl FnMut(Primitive<'_>)) {
    use Primitive::*;
    let (Some(first), Some(last)) = (item.points.first(), item.points.last()) else {
        return;
    };
    let a = (first.x as f32, first.y as f32);
    let b = (last.x as f32, last.y as f32);
    let width = item.width as f32;
    match item.tool {
        AnnotationTool::Rectangle => {
            let c = (b.0, a.1);
            let d = (a.0, b.1);
            for (p, q) in [(a, c), (c, b), (b, d), (d, a)] {
                emit(Line(p, q));
            }
        }
        AnnotationTool::Ellipse => {
            let rx = ((b.0 - a.0).abs() / 2.).max(0.5);
            let ry = ((b.1 - a.1).abs() / 2.).max(0.5);
            let steps = (TAU * rx.max(ry).sqrt()).ceil().clamp(16., 2048.) as u32;
            let mut prev = ((a.0 + b.0) / 2. + rx, (a.1 + b.1) / 2.);
            for i in 1..=steps {
                let (sin, cos) = (TAU * i as f32 / steps as f32).sin_cos();
                let next = ((a.0 + b.0) / 2. + rx * cos, (a.1 + b.1) / 2. + ry * sin);
                emit(Line(prev, next));
                prev = next;
            }
        }
        AnnotationTool::Pen => {
            let mut prev = a;
            if item.points.len() == 1 {
                emit(Line(a, a));
            }
            for p in item.points.iter().skip(1) {
                let next = (p.x as f32, p.y as f32);
                emit(Line(prev, next));
                prev = next;
            }
        }
        AnnotationTool::Arrow => {
            emit(Line(a, b));
            let angle = (b.1 - a.1).atan2(b.0 - a.0);
            let head = (width * 4.).max(10.);
            let wing = |t: f32| (b.0 - head * t.cos(), b.1 - head * t.sin());
            emit(Head(b, wing(angle - FRAC_PI_6), wing(angle + FRAC_PI_6)));
        }
        AnnotationTool::Text => {
            let size = (width * 6.).max(14.);
            for (i, line) in item
                .text
                .as_deref()
                .unwrap_or_default()
                .split('\n')
                .enumerate()
            {
                if !line.is_empty() {
                    emit(Text((a.0, a.1 + i as f32 * size * 1.3), size, line));
                }
            }
        }
        AnnotationTool::Mosaic => {
            let block = (width * 4.).max(8.).round() as u32;
            let Some((x0, y0, right, bottom)) = mosaic_bounds(a, b, bounds) else {
                return;
            };
            for y in (y0..bottom).step_by(block as usize) {
                for x in (x0..right).step_by(block as usize) {
                    emit(Block(x, y, block.min(right - x), block.min(bottom - y)));
                }
            }
        }
    }
}

fn mosaic_bounds(a: Point, b: Point, bounds: (u32, u32)) -> Option<(u32, u32, u32, u32)> {
    let x0 = a.0.min(b.0).max(0.) as u32;
    let y0 = a.1.min(b.1).max(0.) as u32;
    let right = (a.0.max(b.0).max(0.).ceil() as u32).min(bounds.0);
    let bottom = (a.1.max(b.1).max(0.).ceil() as u32).min(bounds.1);
    if x0 >= right || y0 >= bottom {
        return None;
    }
    Some((x0, y0, right, bottom))
}

fn average(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> [u8; 4] {
    let mut sum = [0u64; 4];
    for j in y..y + h {
        for i in x..x + w {
            for (total, value) in sum.iter_mut().zip(img.get_pixel(i, j).0) {
                *total += u64::from(value);
            }
        }
    }
    sum.map(|n| (n / (u64::from(w) * u64::from(h))) as u8)
}

pub fn paint_annotations<'a>(
    painter: &mut Painter<'_>,
    base: &RgbaImage,
    items: impl Iterator<Item = &'a CaptureAnnotation> + Clone,
    scale: f32,
    origin: Point,
) {
    let at = |(x, y): Point| (origin.0 + x * scale, origin.1 + y * scale);
    // Keep earlier block colors so overlapping mosaics retain their original sampling grid.
    let mut blocks = Vec::new();
    for (index, item) in items.clone().enumerate() {
        let mut patch = None;
        if matches!(item.tool, AnnotationTool::Mosaic)
            && index > 0
            && let (Some(a), Some(b)) = (item.points.first(), item.points.last())
            && let Some((x, y, right, bottom)) = mosaic_bounds(
                (a.x as f32, a.y as f32),
                (b.x as f32, b.y as f32),
                base.dimensions(),
            )
        {
            let mut img = image::imageops::crop_imm(base, x, y, right - x, bottom - y).to_image();
            if let Err(error) = rasterize(
                &mut img,
                items.clone().take(index),
                base.dimensions(),
                (x, y),
                &blocks,
            ) {
                eprintln!("{error}");
            }
            patch = Some((img, x, y));
        }
        let color = to_cpui_color(parse_hex_color(&item.color));
        let width = item.width as f32 * scale;
        primitives(item, base.dimensions(), |p| match p {
            Primitive::Line(a, b) if a == b => {
                let (x, y) = at(a);
                painter.rounded(
                    Rect::new(x - width / 2., y - width / 2., width, width),
                    width / 2.,
                    color,
                );
            }
            Primitive::Line(a, b) => painter.line(at(a), at(b), width, color),
            Primitive::Head(a, b, c) => {
                let (a, b, c) = (at(a), at(b), at(c));
                let mut path = Path::new();
                path.move_to(a.0, a.1)
                    .line_to(b.0, b.1)
                    .line_to(c.0, c.1)
                    .close();
                painter.fill_path(&path, cpui::FillRule::NonZero, color);
            }
            Primitive::Text(pos, size, line) => {
                painter.text(Font::ui(size * scale), at(pos), line, color)
            }
            Primitive::Block(x, y, w, h) => {
                let pixel = match &patch {
                    Some((img, left, top)) => average(img, x - left, y - top, w, h),
                    None => average(base, x, y, w, h),
                };
                blocks.push(pixel);
                let pos = at((x as f32, y as f32));
                painter.rect(
                    Rect::new(pos.0, pos.1, w as f32 * scale, h as f32 * scale),
                    to_cpui_color(pixel),
                );
            }
        });
    }
}

// Scan only the strip around a segment, including its two round caps.
fn stroke(img: &mut RgbaImage, a: Point, b: Point, r: f32, color: Rgba<u8>) {
    let r = r + 0.5; // Include the half-pixel antialias fringe.
    if a.0.max(b.0) + r <= 0. || a.0.min(b.0) - r >= img.width() as f32 {
        return;
    }
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let x_at = |y: f32| a.0 + dx * ((y - a.1) / dy).clamp(0., 1.);
    let bottom = ((a.1.max(b.1) + r).max(0.).ceil() as u32).min(img.height());
    for y in (a.1.min(b.1) - r).max(0.) as u32..bottom {
        let py = y as f32 + 0.5;
        let (x0, x1) = if dy == 0. {
            (a.0, b.0)
        } else {
            (x_at(py - r), x_at(py + r))
        };
        let right = ((x0.max(x1) + r).max(0.).ceil() as u32).min(img.width());
        for x in (x0.min(x1) - r).max(0.) as u32..right {
            let (u, v) = (x as f32 + 0.5 - a.0, py - a.1);
            let t = if len2 == 0. {
                0.
            } else {
                ((u * dx + v * dy) / len2).clamp(0., 1.)
            };
            let coverage = r - (u - dx * t).hypot(v - dy * t);
            if coverage >= 1. {
                img.put_pixel(x, y, color);
            } else if coverage > 0. {
                let mut ink = color;
                ink[3] = (255. * coverage).round() as u8;
                img.get_pixel_mut(x, y).blend(&ink);
            }
        }
    }
}

fn triangle(img: &mut RgbaImage, a: Point, b: Point, c: Point, color: Rgba<u8>) {
    let right = (a.0.max(b.0).max(c.0).max(0.).ceil() as u32).min(img.width());
    let bottom = (a.1.max(b.1).max(c.1).max(0.).ceil() as u32).min(img.height());
    for y in a.1.min(b.1).min(c.1).max(0.) as u32..bottom {
        for x in a.0.min(b.0).min(c.0).max(0.) as u32..right {
            if [(a, b), (b, c), (c, a)].iter().all(|&(p, q)| {
                (q.0 - p.0) * (y as f32 + 0.5 - p.1) >= (q.1 - p.1) * (x as f32 + 0.5 - p.0)
            }) {
                img.put_pixel(x, y, color);
            }
        }
    }
}

// Use CPUI's own font fallback for exported text, including CJK. Read only
// coverage from the transparent target to avoid premultiplying the ink twice.
struct TextMask {
    pos: Point,
    size: f32,
    line: String,
}

impl cpui::App for TextMask {
    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        ui.canvas(cpui::Sizing::FILL, cpui::Sizing::FILL)
            .paint(|p| {
                p.text(
                    Font::ui(self.size),
                    self.pos,
                    &self.line,
                    Color::hex(0xffffff),
                );
            });
    }
}

fn draw_text(
    img: &mut RgbaImage,
    pos: Point,
    size: f32,
    line: &str,
    color: Rgba<u8>,
) -> Result<(), String> {
    let x = pos.0.max(0.) as u32;
    let y = pos.1.max(0.) as u32;
    if x >= img.width() || y >= img.height() || pos.1 + size * 2. <= 0. {
        return Ok(());
    }
    let w = img.width() - x;
    let h = (img.height() - y).min(((pos.1 + size * 2.).max(0.).ceil() as u32).saturating_sub(y));
    if w == 0 || h == 0 {
        return Ok(());
    }
    let Ok(mut target) = cpui::Offscreen::new_transparent(w as f32, h as f32, 1.) else {
        return Err("无法创建文字渲染表面，请缩小选区或重试".into());
    };
    let mut mask = TextMask {
        pos: (pos.0 - x as f32, pos.1 - y as f32),
        size,
        line: line.into(),
    };
    cpui::Context::new(cpui::Theme::light()).frame(&mut target, &mut mask);
    for (row, pixels) in target.snapshot().pixels.chunks(w as usize).enumerate() {
        for (col, pixel) in pixels.iter().enumerate() {
            let mut ink = color;
            ink[3] = (pixel >> 24) as u8;
            if ink[3] != 0 {
                img.get_pixel_mut(x + col as u32, y + row as u32)
                    .blend(&ink);
            }
        }
    }
    Ok(())
}

pub fn render_scene_rgba<T: std::borrow::Borrow<CaptureAnnotation>>(
    base: &RgbaImage,
    items: &[T],
) -> Result<RgbaImage, String> {
    let mut img = base.clone();
    rasterize(
        &mut img,
        items.iter().map(|i| i.borrow()),
        base.dimensions(),
        (0, 0),
        &[],
    )?;
    Ok(img)
}

fn rasterize<'a>(
    img: &mut RgbaImage,
    items: impl Iterator<Item = &'a CaptureAnnotation>,
    bounds: (u32, u32),
    (left, top): (u32, u32),
    blocks: &[[u8; 4]],
) -> Result<(), String> {
    let local = |(x, y): Point| (x - left as f32, y - top as f32);
    let mut cached = blocks.iter();
    for item in items {
        let color = Rgba(parse_hex_color(&item.color));
        let mut result = Ok(());
        primitives(item, bounds, |p| match p {
            Primitive::Line(a, b) => stroke(img, local(a), local(b), item.width as f32 / 2., color),
            Primitive::Head(a, b, c) => triangle(img, local(a), local(b), local(c), color),
            Primitive::Text(pos, size, line) => {
                if result.is_ok() {
                    result = draw_text(img, local(pos), size, line, color);
                }
            }
            Primitive::Block(x, y, w, h) => {
                let pixel = cached
                    .next()
                    .copied()
                    .unwrap_or_else(|| average(img, x, y, w, h));
                for j in y.max(top)..(y + h).min(top + img.height()) {
                    for i in x.max(left)..(x + w).min(left + img.width()) {
                        img.put_pixel(i - left, j - top, Rgba(pixel));
                    }
                }
            }
        });
        result?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use popper_core::capture::AnnotationPoint;

    #[test]
    fn render_scene_rgba_handles_partially_outside_annotations() {
        let base = RgbaImage::new(16, 16);
        let items = [
            AnnotationTool::Rectangle,
            AnnotationTool::Arrow,
            AnnotationTool::Mosaic,
        ]
        .map(|tool| CaptureAnnotation {
            id: format!("{tool:?}"),
            tool,
            points: vec![
                AnnotationPoint { x: -4., y: 3. },
                AnnotationPoint { x: 18., y: 17. },
            ],
            text: None,
            color: "#ff0000".into(),
            width: 2.,
        });
        let out = render_scene_rgba(&base, &items).unwrap();
        assert_eq!(out.dimensions(), (16, 16));
    }
}
