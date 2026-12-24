pub mod annotations;
pub mod hover;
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

pub(crate) fn output(ui: &Ui<'_>, app: &mut PopperApp, action: Output) -> Result<(), String> {
    if matches!(action, Output::Pin) {
        let (mut rgba, bounds, annotations) = app.capture.crop_for_pin()?;
        return open_pin(app, &mut rgba, bounds, annotations);
    }
    let (mut rgba, bounds) = app.capture.composite_cropped()?;
    output_image(ui, app, action, &mut rgba, bounds)
}

fn open_pin(
    app: &mut PopperApp,
    rgba: &mut image::RgbaImage,
    bounds: popper_core::capture::CaptureRect,
    annotations: Vec<popper_core::capture::CaptureAnnotation>,
) -> Result<(), String> {
    let id = app
        .capture
        .create_pin_from_rgba(rgba, bounds, annotations, &app.public_settings)?;
    app.sink.send(UiEvent::OpenPin(id));
    Ok(())
}
pub(crate) fn output_image(
    ui: &Ui<'_>,
    app: &mut PopperApp,
    action: Output,
    rgba: &mut image::RgbaImage,
    bounds: popper_core::capture::CaptureRect,
) -> Result<(), String> {
    match action {
        Output::Copy => surface::copy_rgba_to_clipboard_for(ui, rgba)?,
        Output::Pin => open_pin(app, rgba, bounds, Vec::new())?,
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
        if active.demo {
            surface::present_overlay(ui);
        } else {
            surface::configure_overlay(ui, active.screen);
        }
        active.surface_configured = true;
    }
    match active.mode {
        CaptureMode::Frozen => {
            if !active.demo {
                surface::ensure_overlay_bounds(ui, active.screen);
            }
            crate::ui::capture::show(ui, app);
            let Some(active) = &mut app.capture.active else {
                return;
            };
            if active.selection.is_some() || active.mode != CaptureMode::Frozen {
                return;
            }
            let now = std::time::Instant::now();
            if let Some(query) = active.hover.take_due_query(now) {
                app.capture.dispatch_hover_query(query, app.sink.clone());
            } else if let Some(delay) = active.hover.next_wake_delay(now) {
                ui.request_repaint_after(delay);
            }
        }
        CaptureMode::Scrolling => crate::ui::scroll_capture::show(ui, app),
        CaptureMode::Recording => crate::ui::recording::show(ui, active),
    }
}

impl session::PinWindowState {
    pub(crate) fn commit_text(&mut self) {
        if let Some(draft) = self.interaction.text.take() {
            self.selected_annotation = self.annotations.finish_text(draft);
        }
    }

    pub(crate) fn hide_toolbar(&mut self) {
        self.finish_editing();
        self.toolbar_visible = false;
    }

    pub(crate) fn toggle_annotations_visible(&mut self) {
        if self.annotations_visible {
            self.finish_editing();
        }
        self.annotations_visible = !self.annotations_visible;
    }

    fn finish_editing(&mut self) {
        self.commit_text();
        self.selected_annotation = None;
        self.interaction.object_drag = None;
        self.interaction.last_click = None;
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

#[cfg(test)]
mod tests {
    use super::*;
    use annotations::TextDraft;
    use popper_core::{
        capture::{AnnotationPoint, CaptureRect},
        models::{AppSettings, PublicSettings},
    };

    #[test]
    fn hiding_toolbar_and_annotations_commits_text_drafts() {
        let mut runtime = CaptureRuntime::default();
        let bounds = CaptureRect {
            x: 0,
            y: 0,
            width: 8,
            height: 8,
        };
        let settings = PublicSettings::from_settings(&AppSettings::default(), |_| false);
        runtime
            .create_pin_from_rgba(&mut image::RgbaImage::new(8, 8), bounds, vec![], &settings)
            .unwrap();
        let pin = &mut runtime.pins[0];
        let draft = |text: &str| TextDraft {
            id: text.into(),
            point: AnnotationPoint { x: 1., y: 2. },
            text: text.into(),
            color: "#ff0000".into(),
            width: 2,
        };
        pin.toolbar_visible = true;
        pin.interaction.text = Some(draft("keep me"));
        pin.hide_toolbar();
        assert!(!pin.toolbar_visible);
        assert!(pin.interaction.text.is_none());
        assert_eq!(pin.annotations.items[0].text.as_deref(), Some("keep me"));

        pin.interaction.text = Some(draft("second"));
        pin.toggle_annotations_visible();
        assert!(!pin.annotations_visible);
        assert!(pin.interaction.text.is_none());
        assert_eq!(pin.annotations.items[1].text.as_deref(), Some("second"));
    }
}
