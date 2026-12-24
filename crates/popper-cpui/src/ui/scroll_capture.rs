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
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(50);
const SAVE: &str = "scroll-save-png";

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

fn viewport(ui: &mut Ui, w: f32, h: f32, target_y: f32, target_h: f32, color: Color) {
    let target_h = target_h.max(4.).min(h);
    let target_y = target_y.clamp(0., h - target_h);
    let now = Instant::now();
    let (y, height, moving) = ui.local_mut(
        "scroll-viewport-motion",
        || (target_y, target_h, target_y, target_h, now),
        |motion| {
            let (from_y, from_h, to_y, to_h, started) = *motion;
            let t = (now.duration_since(started).as_secs_f32() / 0.160).min(1.);
            let ease = 1. - (1. - t).powi(3);
            let y = from_y + (to_y - from_y) * ease;
            let height = from_h + (to_h - from_h) * ease;
            let changed = (to_y - target_y).abs() > 0.5 || (to_h - target_h).abs() > 0.5;
            if changed {
                *motion = (y, height, target_y, target_h, now);
            }
            (
                y,
                height,
                changed || (t < 1. && (from_y != to_y || from_h != to_h)),
            )
        },
    );
    if moving {
        ui.request_repaint_after(Duration::from_millis(16));
    }
    let height = height.min(h);
    let y = y.clamp(0., h - height);
    let edge = 2_f32.min(w).min(height);
    ui.canvas(w, h).paint(|p| {
        p.rect(Rect::new(0., y, w, height), color.alpha(0.10));
        for r in [
            Rect::new(0., y, w, edge),
            Rect::new(0., y + height - edge, w, edge),
            Rect::new(0., y, edge, height),
            Rect::new(w - edge, y, edge, height),
        ] {
            p.rect(r, color);
        }
    });
}

fn controls(ui: &mut Ui, active: &ActiveCapture, state: &ScrollSessionState) -> Option<Action> {
    const PENDING: &str = "scroll-pending-right-close";
    let mut right_cancel = false;
    let mut right_pending = false;
    if ui.local(PENDING, || false) || (!active.saving && ui.input().secondary) {
        let down = surface::secondary_button_down();
        ui.local_mut(PENDING, || false, |pending| *pending = down);
        if down {
            right_pending = true;
            ui.request_repaint_after(Duration::from_millis(8));
        } else {
            right_cancel = true;
        }
    }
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
    let progress = &state.progress;
    let unmatched = !state.stopped && progress.status == ScrollStatus::Unmatched;
    let border_color = Color::hex(if unmatched { 0xedb451 } else { 0x48cb85 });
    let area = rect(state.selection);
    let mut panel = rect(state.layout.panel);
    let bar = rect(state.layout.toolbar);
    if state.layout.panel.intersect(state.layout.toolbar).is_some() {
        panel.h = (bar.y - panel.y - 4.).max(1.);
    }
    let mut action = None;
    ui.stack().size(w, h).children(|ui| {
        if active.demo {
            ui.image(&active.base_bitmap).size(
                active.screen.width as f32 * scale,
                active.screen.height as f32 * scale,
            );
        }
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
                p.rect(mask, Color::hex(0x000000).alpha(0.40));
            }
            for edge in [
                Rect::new(x - 2., y - 2., width + 4., 2.),
                Rect::new(x - 2., bottom, width + 4., 2.),
                Rect::new(x - 2., y, 2., height),
                Rect::new(right, y, 2., height),
            ] {
                p.rect(edge, border_color);
            }
        });

        if let Some(bitmap) = &state.preview_bitmap {
            let fit = (panel.w / progress.width as f32).min(panel.h / progress.height as f32);
            let width = progress.width as f32 * fit;
            let height = progress.height as f32 * fit;
            let left = if panel.x < area.x
                || state.layout.panel.x as u32 + state.layout.panel.width >= active.screen.width
            {
                panel.x + panel.w - width
            } else {
                panel.x
            };
            ui.stack()
                .offset(left, panel.y + panel.h - height)
                .size(width, height)
                .rounded(4)
                .bg(Color::hex(0xffffff))
                .shadow(8, 2, Color::hex(0x000000).alpha(0.40))
                .children(|ui| {
                    ui.image(bitmap).size(width, height);
                    viewport(
                        ui,
                        width,
                        height,
                        progress.viewport.y as f32 * fit,
                        progress.viewport.height as f32 * fit,
                        border_color,
                    );
                });
            ui.row()
                .offset(left, (panel.y + panel.h - height - 26.).max(4.))
                .px(7)
                .py(3)
                .rounded(4)
                .bg(Color::hex(0x171b25).alpha(0.92))
                .children(|ui| {
                    ui.text(format!("{} × {} px", progress.width, progress.height))
                        .text_size(12)
                        .tabular_nums(true)
                        .text_color(Color::hex(0xf4f6fa));
                });
        }
        let message = if let Some(err) = active.error.as_deref() {
            let tone = if err.starts_with("采集已停止") {
                (Color::hex(0x1e293b), Color::hex(0xe2e8f0))
            } else {
                (Color::hex(0x742732), Color::hex(0xfff0f0))
            };
            Some((err, tone))
        } else {
            match progress.status {
                ScrollStatus::Unmatched if unmatched => Some((
                    "滚回已截取的位置后继续",
                    (Color::hex(0x5c4314), Color::hex(0xfde68a)),
                )),
                ScrollStatus::Limit if !state.stopped => Some((
                    "已达到长图容量上限，请输出图片",
                    (Color::hex(0x5c4314), Color::hex(0xfde68a)),
                )),
                _ => None,
            }
        };
        if let Some((message, (bg, fg))) = message {
            ui.column()
                .offset(panel.x, panel.y)
                .size(panel.w, panel.h)
                .justify_end()
                .children(|ui| {
                    ui.column()
                        .w_fill()
                        .p(8)
                        .rounded(6)
                        .bg(bg.alpha(0.96))
                        .children(|ui| {
                            ui.text(message).text_size(12).text_color(fg);
                        });
                });
        }
        if active.demo && state.stitcher.is_some() && progress.status != ScrollStatus::Limit {
            ui.row().offset(12., 12.).children(|ui| {
                if ui.button("模拟滚动帧").small().clicked() {
                    action = Some(Action::Simulate);
                }
            });
        }
        use super::capture_bar::{OutputAction, output_toolbar};
        if let Some(choice) = output_toolbar(ui, bar, active.saving) {
            action = Some(match choice {
                OutputAction::Save => Action::Save,
                OutputAction::Pin => Action::Output(Output::Pin),
                OutputAction::Ask => Action::Output(Output::Ask),
                OutputAction::Copy => Action::Output(Output::Copy),
                OutputAction::Cancel => Action::Cancel,
            });
        }
    });
    if right_cancel {
        Some(Action::Cancel)
    } else if right_pending {
        None
    } else {
        action
    }
}

// Continue the selected pixels with deterministic rows, retaining overlap between frames.
fn simulate(ui: &Ui, active: &mut ActiveCapture) -> Result<(), String> {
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
    state.poll(ui, active.screen, active.scale)
}

fn dispatch(ui: &mut Ui, app: &mut PopperApp, action: Action) -> Result<bool, String> {
    let active = app.capture.active.as_mut().unwrap();
    match action {
        Action::Cancel => return Ok(true),
        Action::Simulate => return simulate(ui, active).map(|_| false),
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
        let result = capture::output_image(ui, app, output, image, bounds);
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
        && let Err(error) = active.begin_scroll(ui)
    {
        restore(ui, active);
        active.error = Some(error);
        ui.request_repaint();
        return;
    }
    let state = active.scroll.as_mut().unwrap();
    if !state.stopped && state.progress.status != ScrollStatus::Limit {
        if state.preview_bitmap.is_none() || state.last_poll.elapsed() >= POLL {
            active.error = state.poll(ui, active.screen, active.scale).err();
        }
        if state.progress.status != ScrollStatus::Limit {
            ui.request_repaint_after(POLL.saturating_sub(state.last_poll.elapsed()));
        }
    }
    let escape = ui.take_key(Key::Escape);
    #[cfg(windows)]
    let escape = if !active.demo {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
        let down = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } < 0;
        let pressed = (escape || down) && !state.escape_down;
        state.escape_down = down;
        ui.request_repaint_after(Duration::from_millis(32));
        pressed
    } else {
        escape
    };
    let cancel = escape && !active.saving;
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
            None => active.error = Some("采集已停止，内容已保留，可重新输出".into()),
        }
    }
    let action = if cancel {
        Some(Action::Cancel)
    } else if !active.saving && ui.shortcut_pressed(cpui::Shortcut::command('c')) {
        Some(Action::Output(Output::Copy))
    } else if !active.saving && ui.shortcut_pressed(cpui::Shortcut::command('s')) {
        Some(Action::Save)
    } else if !active.saving && ui.take_key(Key::Enter) {
        Some(Action::Output(Output::Copy))
    } else {
        controls(ui, active, active.scroll.as_ref().unwrap())
    };
    if let Some(action) = action {
        if matches!(action, Action::Cancel) {
            let state = active.scroll.as_ref().unwrap();
            if !state.stopped && state.progress.height > state.selection.height {
                if let Err(e) = active.finish_scroll() {
                    active.error = Some(e);
                } else {
                    active.error = Some("采集已停止，可输出或再次按 Esc 放弃".into());
                }
                ui.request_repaint();
                return;
            }
        }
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
