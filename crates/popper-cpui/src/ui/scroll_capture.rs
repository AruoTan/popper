use crate::{
    app::PopperApp,
    capture::{
        self, Output,
        session::{ActiveCapture, CaptureMode, ScrollSessionState},
        surface,
    },
};
use cpui::{Color, FileDialog, FileDialogOutcome, Key, Rect, Ui};
use popper_core::capture::{CaptureRect, ScrollStatus};
use std::time::Duration;

const POLL: Duration = Duration::from_millis(50);
const SAVE: &str = "scroll-save-png";

fn enter(ui: &Ui, active: &mut ActiveCapture) -> Result<(), String> {
    // Exclude the frozen overlay before the producer can sample its first frame.
    if !active.demo {
        surface::set_exclude_from_capture(ui, true)?;
    }
    #[cfg(windows)]
    if !active.demo {
        active.overlay_hwnd = surface::hwnd_from_ui(ui).ok_or("截图窗口句柄不可用")?;
    }
    active.begin_scroll()?;
    let state = active.scroll.as_mut().unwrap();
    if !active.demo {
        surface::apply_passthrough_hole(
            ui,
            active.screen,
            Some(state.selection),
            &[state.layout.panel, state.layout.toolbar],
        )?;
        state.surface_applied = true;
    }
    Ok(())
}

fn restore(ui: &Ui, active: &mut ActiveCapture) {
    if let Some(mut state) = active.scroll.take() {
        state.stop();
    }
    if !active.demo {
        surface::clear_passthrough_hole(ui);
        if let Err(e) = surface::set_exclude_from_capture(ui, false) {
            eprintln!("恢复截图窗口失败：{e}");
        }
    }
    active.mode = CaptureMode::Frozen;
}

enum Action {
    Output(Output),
    Save,
    Simulate,
    Cancel,
}

fn controls(ui: &mut Ui, active: &ActiveCapture, state: &ScrollSessionState) -> Option<Action> {
    let (w, h) = ui.window_size();
    let scale = (w / active.screen.width as f32).min(h / active.screen.height as f32);
    let rect = |r: CaptureRect| {
        Rect::new(
            r.x as f32 * scale,
            r.y as f32 * scale,
            r.width as f32 * scale,
            r.height as f32 * scale,
        )
    };
    let area = rect(state.selection);
    let mut panel = rect(state.layout.panel);
    let bar = rect(state.layout.toolbar);
    if state.layout.panel.intersect(state.layout.toolbar).is_some() {
        panel.h = (bar.y - panel.y - 4.).max(1.);
    }
    let mut action = None;
    ui.stack().size(w, h).children(|ui| {
        ui.image(&active.base_bitmap).size(
            active.screen.width as f32 * scale,
            active.screen.height as f32 * scale,
        );
        ui.canvas(w, h).paint(|p| {
            let Rect {
                x,
                y,
                w: width,
                h: height,
            } = area;
            let right = x + width;
            let bottom = y + height;
            for mask in [
                Rect::new(0., 0., w, y),
                Rect::new(0., bottom, w, h - bottom),
                Rect::new(0., y, x, height),
                Rect::new(right, y, w - right, height),
            ] {
                p.rect(mask, Color::hex(0x081126).alpha(0.52));
            }
            for edge in [
                Rect::new(x - 2., y - 2., width + 4., 2.),
                Rect::new(x - 2., bottom, width + 4., 2.),
                Rect::new(x - 2., y, 2., height),
                Rect::new(right, y, 2., height),
            ] {
                p.rect(edge, Color::hex(0x32d9ff));
            }
        });
        let progress = &state.progress;
        let (label, color) = if state.stopped {
            ("已停止", 0x475569)
        } else {
            match progress.status {
                ScrollStatus::Appended => ("拼接中", 0x08765a),
                ScrollStatus::Unchanged => ("等待滚动", 0x365782),
                ScrollStatus::Unmatched => ("未匹配，请回滚", 0xb45309),
                ScrollStatus::Tracked => ("定位中", 0x2563eb),
                ScrollStatus::Limit => ("已达上限", 0xa12531),
            }
        };
        let simulate = state.stitcher.is_some();
        let chrome = if simulate { 108. } else { 76. };
        let (bw, bh) = state
            .preview_bitmap
            .as_ref()
            .map(|b| b.size())
            .unwrap_or((1, 1));
        let fit = ((panel.w - 16.).max(1.) / bw as f32).min((panel.h - chrome).max(1.) / bh as f32);
        let height = bh as f32 * fit + chrome;
        ui.column()
            .offset(panel.x, (panel.y + panel.h - height).max(0.))
            .size(panel.w, height)
            .p(8)
            .gap(4)
            .items_center()
            .rounded(10)
            .bg_surface()
            .children(|ui| {
                if let Some(bitmap) = &state.preview_bitmap {
                    ui.image(bitmap).size(bw as f32 * fit, bh as f32 * fit);
                }
                ui.text(format!("{} × {}", progress.width, progress.height));
                ui.row()
                    .rounded(6)
                    .p(3)
                    .bg(Color::hex(color))
                    .children(|ui| {
                        ui.text(label).text_color(Color::hex(0xffffff));
                    });
                if simulate && ui.button("模拟滚动帧").small().clicked() {
                    action = Some(Action::Simulate);
                }
            });
        ui.row()
            .offset(bar.x, bar.y)
            .size(bar.w, bar.h)
            .items_center()
            .rounded(10)
            .bg_surface()
            .p(4)
            .gap(2)
            .children(|ui| {
                let unit = (bar.w - 16.) / 16.;
                for (label, weight, choice) in [
                    ("复制", 2.8, Action::Output(Output::Copy)),
                    ("保存 PNG", 4.5, Action::Save),
                    ("贴图", 2.8, Action::Output(Output::Pin)),
                    ("问 AI", 3.1, Action::Output(Output::Ask)),
                    ("取消", 2.8, Action::Cancel),
                ] {
                    if ui
                        .button(label)
                        .small()
                        .w(unit * weight)
                        .disabled(active.saving)
                        .clicked()
                    {
                        action = Some(choice);
                    }
                }
            });
        if let Some(error) = &active.error {
            ui.row()
                .offset(12, 12)
                .p(8)
                .rounded(6)
                .bg(Color::hex(0xa12531))
                .children(|ui| {
                    ui.text(error).text_color(Color::hex(0xffffff));
                });
        }
    });
    action
}

// Continue the selected pixels with deterministic rows, retaining overlap between frames.
fn simulate(active: &mut ActiveCapture) -> Result<(), String> {
    let state = active.scroll.as_mut().unwrap();
    let r = state.selection;
    let offset = state.progress.height - r.height + r.height / 4;
    let frame = image::RgbaImage::from_fn(r.width, r.height, |x, y| {
        let row = offset + y;
        if row < r.height {
            *active
                .base_image
                .get_pixel(r.x as u32 + x, r.y as u32 + row)
        } else {
            let [red, green, blue, _] = row.wrapping_mul(2654435761).to_be_bytes();
            image::Rgba([red, green ^ (x as u8), blue, 255])
        }
    });
    state.progress = state.stitcher.as_mut().unwrap().push(frame);
    state.poll()
}

fn dispatch(ui: &mut Ui, app: &mut PopperApp, action: Action) -> Result<bool, String> {
    let active = app.capture.active.as_mut().unwrap();
    match action {
        Action::Cancel => return Ok(true),
        Action::Simulate => return simulate(active).map(|_| false),
        _ => active.finish_scroll()?,
    }
    if let Action::Output(output) = action {
        // Keep ownership of the cached image across fallible clipboard, pin and AI operations.
        let mut state = active.scroll.take().unwrap();
        let image = state.composed.as_mut().unwrap();
        let bounds = CaptureRect {
            x: active.screen.x + state.selection.x,
            y: active.screen.y + state.selection.y,
            width: image.width(),
            height: image.height(),
        };
        let result = capture::output_image(app, output, image, bounds);
        app.capture.active.as_mut().unwrap().scroll = Some(state);
        result.map(|_| true)
    } else {
        active.saving = true;
        ui.show_file_dialog(
            SAVE,
            FileDialog::save_file()
                .title("保存长图")
                .file_name("Popper-scroll.png")
                .filter("PNG 图片", &["png"]),
        );
        Ok(false)
    }
}

pub(crate) fn show(ui: &mut Ui, app: &mut PopperApp) {
    let active = app.capture.active.as_mut().unwrap();
    if active.scroll.is_none()
        && let Err(error) = enter(ui, active)
    {
        restore(ui, active);
        active.error = Some(error);
        ui.request_repaint();
        return;
    }
    let state = active.scroll.as_mut().unwrap();
    if !state.stopped {
        if state.preview_bitmap.is_none() || state.last_poll.elapsed() >= POLL {
            active.error = state.poll().err();
        }
        ui.request_repaint_after(POLL);
    }
    if active.saving
        && let Some(outcome) = ui.file_dialog_outcome(SAVE)
    {
        active.saving = false;
        let saved = match outcome {
            FileDialogOutcome::Chosen(paths) => paths
                .first()
                .map(|path| capture::save_rgba_to_path(state.composed.as_ref().unwrap(), path)),
            FileDialogOutcome::Cancelled => None,
            _ => Some(Err("无法打开保存对话框".into())),
        };
        match saved {
            Some(Ok(())) => {
                restore(ui, active);
                ui.request_close();
                return;
            }
            Some(Err(e)) => active.error = Some(format!("保存失败：{e}")),
            None => {}
        }
    }
    let action = if ui.take_key(Key::Escape) {
        Some(Action::Cancel)
    } else {
        controls(ui, active, active.scroll.as_ref().unwrap())
    };
    if let Some(action) = action {
        active.error = None;
        let result = dispatch(ui, app, action);
        let active = app.capture.active.as_mut().unwrap();
        match result {
            Ok(true) => {
                restore(ui, active);
                ui.request_close();
            }
            Ok(false) => ui.request_repaint(),
            Err(e) => {
                active.error = Some(e);
                ui.request_repaint();
            }
        }
    }
}
