pub mod scene;
pub mod session;
pub mod surface;

use crate::{app::PopperApp, bridge::UiEvent};
use cpui::Ui;
use session::{CaptureMode, CaptureRuntime};

pub(crate) enum Output {
    Copy,
    Pin,
    Ask,
}

pub(crate) fn save_rgba_to_path(
    rgba: &image::RgbaImage,
    path: &std::path::Path,
) -> Result<(), String> {
    use std::{fs, io::Write};
    let bytes = scene::encode_png(rgba)?;
    let temp = path.with_file_name(format!(".popper-{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    result
        .and_then(|_| popper_core::atomic_file::replace_file(&temp, path))
        .map_err(|e| {
            let _ = fs::remove_file(&temp);
            e.to_string()
        })
}

pub(crate) fn output(app: &mut PopperApp, action: Output) -> Result<(), String> {
    let (mut rgba, bounds) = app.capture.composite_cropped()?;
    output_image(app, action, &mut rgba, bounds)
}

pub(crate) fn output_image(
    app: &mut PopperApp,
    action: Output,
    rgba: &mut image::RgbaImage,
    bounds: popper_core::capture::CaptureRect,
) -> Result<(), String> {
    match action {
        Output::Copy => surface::copy_rgba_to_clipboard(rgba)?,
        Output::Pin => {
            let id = app
                .capture
                .create_pin_from_rgba(rgba, bounds, &app.public_settings)?;
            app.sink.send(UiEvent::OpenPin(id));
        }
        Output::Ask => {
            let attachment = CaptureRuntime::attach_rgba_to_quick_ask(rgba)?;
            let attachments = &mut app.quick_ask.attachments;
            popper_core::quick_ask::validate_attachments(
                attachments
                    .iter()
                    .map(|a| &a.payload)
                    .chain(std::iter::once(&attachment.payload)),
            )?;
            attachments.push(attachment);
            app.sink.send(UiEvent::OpenQuickAsk);
        }
    }
    Ok(())
}

pub(crate) fn show(ui: &mut Ui<'_>, app: &mut PopperApp) {
    let Some(active) = &mut app.capture.active else {
        ui.request_close();
        return;
    };
    if !active.surface_configured {
        surface::configure_overlay(ui);
        active.surface_configured = true;
    }
    match active.mode {
        CaptureMode::Frozen => crate::ui::capture::show(ui, app),
        CaptureMode::Scrolling => crate::ui::scroll_capture::show(ui, app),
        CaptureMode::Recording => crate::ui::recording::show(ui, active),
    }
}

impl session::PinWindowState {
    pub(crate) fn hide_toolbar(&mut self) {
        self.toolbar_visible = false;
        self.interaction.text = None;
        self.interaction.draft = None;
    }
}

pub(crate) fn show_pin(ui: &mut Ui<'_>, app: &mut PopperApp, index: usize, toolbar: bool) {
    let pin = &mut app.capture.pins[index];
    let was_visible = pin.toolbar_visible;
    if toolbar {
        crate::ui::pin_toolbar::show(ui, pin)
    } else {
        crate::ui::pin::show(ui, pin)
    }
    // Window creation and paired close requests run in App::update.
    if was_visible != pin.toolbar_visible || pin.interaction.closing {
        ui.waker().wake();
    }
}
