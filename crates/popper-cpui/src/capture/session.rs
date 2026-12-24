use super::{
    annotations::{self, AnnotationHistory, TextDraft},
    hover::{CaptureHover, HoverQuery},
    scene, surface,
};
use crate::attachments::SelectedAttachment;
use crate::bridge::{CpuiActionSink, UiEvent};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::RgbaImage;
#[cfg(windows)]
use popper_core::capture::{
    CaptureCandidate,
    animations::{AnimationPause, WindowsSettings},
    platform,
    recognition::Recognition,
};
use popper_core::{
    capture::{
        AnnotationPoint, CaptureAnnotation, CapturePoint, CaptureRect, CaptureTarget, CaptureTool,
    },
    models::PublicSettings,
    quick_ask::{Attachment, MAX_ATTACHMENT_BYTES},
};
#[cfg(windows)]
use std::sync::Arc;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    Frozen,
    Scrolling,
    Recording,
}

pub enum Drag {
    Select {
        start: (i32, i32),
        moved: bool,
    },
    Move {
        start: (i32, i32),
        moved: bool,
        rect: CaptureRect,
    },
    Resize {
        start: (i32, i32),
        moved: bool,
        rect: CaptureRect,
        handle: (i32, i32),
    },
    Draw {
        start: (i32, i32),
        moved: bool,
    },
    Object {
        start: (i32, i32),
        moved: bool,
        original: CaptureAnnotation,
    },
}

pub struct ActiveCapture {
    pub recording: Option<crate::ui::recording::RecordingSessionState>,
    pub scroll: Option<ScrollSessionState>,
    pub demo: bool,
    pub drag: Option<Drag>,
    pub draft_annotation: Option<CaptureAnnotation>,
    pub text_draft: Option<TextDraft>,
    pub color_format: popper_core::capture::CaptureColorFormat,
    pub shift_down: bool,
    pub shift_color_toggle: bool,
    pub color_picker_open: bool,
    pub last_click: Option<(std::time::Instant, (f32, f32))>,
    pub last_pointer: Option<(f32, f32)>,
    pub magnifier_cache: Option<((i32, i32), cpui::Bitmap)>,
    pub saving: bool,
    pub id: String,
    pub screen: CaptureRect,
    pub scale: f64,
    pub base_image: RgbaImage,
    pub base_bitmap: cpui::Bitmap,
    // Selection, targets and annotations use pixels relative to the monitor.
    pub selection: Option<CaptureRect>,
    pub targets: Vec<CaptureTarget>,
    pub target_handles: Vec<usize>,
    pub pointer: CapturePoint,
    pub hover: CaptureHover,
    pub tool: CaptureTool,
    pub color: String,
    pub color_hex_draft: String,
    pub line_width: u8,
    pub pending_prefs: Option<(String, u8, Instant)>,
    pub annotations: AnnotationHistory,
    pub selected_annotation: Option<String>,
    pub mode: CaptureMode,
    pub error: Option<String>,
    pub surface_configured: bool,
    #[cfg(windows)]
    pub overlay_hwnd: isize,
    #[cfg(windows)]
    pub foreground_hwnd: usize,
    #[cfg(windows)]
    pub(crate) animation_pause: Option<AnimationPause>,
}

#[derive(Default)]
pub struct PinInteraction {
    pub last_click: Option<(std::time::Instant, (f32, f32))>,
    pub menu: Option<(f32, f32)>,
    pub moving: Option<(f32, f32, bool, Option<CapturePoint>)>,
    pub draft: Option<CaptureAnnotation>,
    pub text: Option<TextDraft>,
    pub object_drag: Option<(AnnotationPoint, bool, CaptureAnnotation)>,
    pub closing: bool,
    pub destroy: bool,
    pub notice: Option<(std::borrow::Cow<'static, str>, std::time::Instant)>,
}

pub struct PinWindowState {
    pub scale: f64,
    pub created_at: std::time::Instant,
    pub color_picker_open: bool,
    pub interaction: PinInteraction,
    pub id: String,
    pub bitmap: cpui::Bitmap,
    pub rgba: RgbaImage,
    pub bounds: CaptureRect,
    pub zoom: f64,
    pub opacity: f64,
    pub always_on_top: bool,
    pub error: Option<String>,
    pub toolbar_visible: bool,
    pub selected_annotation: Option<String>,
    pub annotations_visible: bool,
    pub tool: CaptureTool,
    pub color: String,
    pub color_hex_draft: String,
    pub line_width: u8,
    pub annotations: AnnotationHistory,
}
impl PinWindowState {
    pub fn logical_bounds(&self) -> cpui::Rect {
        let scale = self.scale.max(1.) as f32;
        let b = self.bounds;
        cpui::Rect::new(
            b.x as f32 / scale,
            b.y as f32 / scale,
            b.width as f32 / scale,
            b.height as f32 / scale,
        )
    }
}

pub struct CaptureRuntime {
    #[cfg(windows)]
    recognition: Arc<Recognition>,
    pub active: Option<ActiveCapture>,
    pub pins: Vec<PinWindowState>,
    pub pins_visible: bool,
    closed: Option<PinWindowState>,
}
impl Default for CaptureRuntime {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            recognition: Arc::new(Recognition::new()),
            active: None,
            pins: vec![],
            pins_visible: true,
            closed: None,
        }
    }
}

type ScreenSnapshot = (
    CaptureRect,
    f64,
    RgbaImage,
    Vec<CaptureTarget>,
    Vec<usize>,
    Option<CapturePoint>,
);
fn demo_screen() -> ScreenSnapshot {
    let screen = CaptureRect {
        x: 0,
        y: 0,
        width: 1280,
        height: 800,
    };
    let mut image = RgbaImage::from_fn(screen.width, screen.height, |x, y| {
        image::Rgba([30 + (x / 16) as u8, 65 + (y / 9) as u8, 154, 255])
    });
    let mut targets = Vec::new();
    for (x, y, width, height, label, accent) in [
        (72, 76, 710, 456, "文件", [59, 117, 202, 255]),
        (656, 160, 528, 392, "浏览器", [15, 146, 132, 255]),
        (335, 408, 566, 330, "笔记", [157, 97, 191, 255]),
    ] {
        for dy in 0..height {
            for dx in 0..width {
                let pixel = if dy < 36 {
                    accent
                } else if dx < width / 5 {
                    [224, 230, 242, 255]
                } else if dy % 40 < 10 && dx > width / 4 && dx < width - 36 {
                    [202, 213, 230, 255]
                } else {
                    [247, 249, 253, 255]
                };
                image.put_pixel(x + dx, y + dy, image::Rgba(pixel));
            }
        }
        targets.push(CaptureTarget {
            rect: CaptureRect {
                x: x as i32,
                y: y as i32,
                width,
                height,
            },
            label: label.into(),
            controls: vec![],
        });
    }
    targets.reverse();
    let handles = vec![0; targets.len()];
    (screen, 1., image, targets, handles, None)
}

#[cfg(windows)]
fn local_rect(rect: CaptureRect, window: CaptureRect, screen: CaptureRect) -> Option<CaptureRect> {
    let clipped = rect.intersect(window)?.intersect(screen)?;
    Some(CaptureRect {
        x: clipped.x - screen.x,
        y: clipped.y - screen.y,
        ..clipped
    })
}

#[cfg(windows)]
fn native_screen(
    session_id: &str,
    foreground: usize,
    recognition: &Recognition,
) -> Result<ScreenSnapshot, String> {
    let (monitor, screen, scale) = platform::screen()?;
    if u64::from(screen.width) * u64::from(screen.height)
        > popper_core::capture::clipboard::MAX_PIXELS
    {
        return Err("显示器图像尺寸超过当前限制".into());
    }
    let mut windows = platform::windows();
    platform::snapshot_controls(&mut windows, screen);
    let pointer = platform::cursor()
        .ok()
        .filter(|&(x, y)| screen.contains(x, y));
    let snapshot = windows
        .iter()
        .position(|w| w.handle == foreground)
        .and_then(|i| {
            let bounds = windows[i].rect.intersect(screen)?;
            Some((i, recognition.snapshot(session_id, foreground, bounds)))
        });
    platform::flush();
    let image = monitor.capture_image().map_err(|e| e.to_string())?;
    if image.dimensions() != (screen.width, screen.height) {
        return Err("屏幕尺寸已变化，请重新截图".into());
    }
    if let Some((i, request)) = snapshot {
        windows[i].controls.extend(request.finish());
    }
    if let Some((x, y)) = pointer
        && let Some(w) = windows.iter().find(|w| w.rect.contains(x, y))
    {
        recognition.warm_up(session_id, w.handle, x, y);
    }
    let (targets, handles) = windows
        .into_iter()
        .filter_map(|w| {
            let rect = local_rect(w.rect, w.rect, screen)?;
            let controls = w
                .controls
                .into_iter()
                .filter_map(|c| {
                    Some(CaptureCandidate {
                        rect: local_rect(c.rect, w.rect, screen)?,
                        ..c
                    })
                })
                .collect();
            Some((
                CaptureTarget {
                    rect,
                    label: w.title,
                    controls,
                },
                w.handle,
            ))
        })
        .unzip();
    let pointer = pointer.map(|(x, y)| CapturePoint {
        x: x - screen.x,
        y: y - screen.y,
    });
    Ok((screen, scale, image, targets, handles, pointer))
}

impl CaptureRuntime {
    pub fn dispatch_hover_query(&mut self, query: HoverQuery, sink: CpuiActionSink) {
        let Some(active) = &self.active else { return };
        let session_id = active.id.clone();
        let target_index = active
            .targets
            .iter()
            .position(|t| t.rect.contains(query.point.x, query.point.y));
        #[cfg(windows)]
        if !active.demo
            && let Some(i) = target_index
        {
            let handle = active.target_handles[i];
            let screen = active.screen;
            let rect = active.targets[i].rect;
            let window = CaptureRect {
                x: screen.x + rect.x,
                y: screen.y + rect.y,
                ..rect
            };
            let recognition = Arc::clone(&self.recognition);
            std::thread::spawn(move || {
                let result = recognition.query(
                    &session_id,
                    handle,
                    screen.x + query.point.x,
                    screen.y + query.point.y,
                );
                let candidates = result
                    .candidates
                    .into_iter()
                    .filter_map(|c| {
                        Some(CaptureCandidate {
                            rect: local_rect(c.rect, window, screen)?,
                            ..c
                        })
                    })
                    .collect();
                sink.send(UiEvent::CaptureCandidates {
                    session_id,
                    query,
                    target_index,
                    candidates,
                    pending: result.pending,
                });
            });
            return;
        }
        sink.send(UiEvent::CaptureCandidates {
            session_id,
            query,
            target_index,
            candidates: vec![],
            pending: false,
        });
    }
    pub fn start_capture(&mut self, settings: &PublicSettings, demo: bool) -> Result<(), String> {
        if self.active.is_some() {
            return Err("正在截图".into());
        }
        let id = Uuid::new_v4().to_string();
        #[cfg(windows)]
        let foreground_hwnd = if demo { 0 } else { platform::foreground() };
        #[cfg(windows)]
        let (screen, scale, base_image, targets, target_handles, initial_pointer) = if demo {
            demo_screen()
        } else {
            native_screen(&id, foreground_hwnd, &self.recognition)?
        };
        #[cfg(not(windows))]
        let (screen, scale, base_image, targets, target_handles, initial_pointer) =
            { demo_screen() };
        let base_bitmap = scene::rgba_to_bitmap(&base_image)?;
        let mut hover = CaptureHover::default();
        if let Some(at) = &initial_pointer {
            let logical = 1. / scale as f32;
            hover.update_pointer(at.clone(), &targets, screen, (logical, logical));
        }
        let pointer = initial_pointer.unwrap_or(CapturePoint {
            x: (screen.width / 2) as i32,
            y: (screen.height / 2) as i32,
        });
        self.active = Some(ActiveCapture {
            recording: None,
            scroll: None,
            demo: demo || cfg!(not(windows)),
            id,
            screen,
            scale,
            base_image,
            base_bitmap,
            selection: None,
            drag: None,
            draft_annotation: None,
            text_draft: None,
            color_format: popper_core::capture::CaptureColorFormat::Hex,
            shift_down: false,
            shift_color_toggle: false,
            color_picker_open: false,
            last_click: None,
            last_pointer: None,
            magnifier_cache: None,
            saving: false,
            targets,
            hover,
            pointer,
            target_handles,
            tool: CaptureTool::Select,
            color: settings.capture.color.clone(),
            color_hex_draft: settings.capture.color.clone(),
            line_width: settings.capture.line_width,
            pending_prefs: None,
            annotations: AnnotationHistory::default(),
            selected_annotation: None,
            mode: CaptureMode::Frozen,
            error: None,
            surface_configured: false,
            #[cfg(windows)]
            overlay_hwnd: 0,
            #[cfg(windows)]
            foreground_hwnd,
            #[cfg(windows)]
            animation_pause: if demo {
                None
            } else {
                Some(AnimationPause::suspend(WindowsSettings::acquire()?)?)
            },
        });
        Ok(())
    }
    pub fn cancel_capture(&mut self) {
        #[cfg(windows)]
        if let Some(mut active) = self.active.take() {
            if !active.demo {
                self.recognition.stop();
                self.recognition = Arc::new(Recognition::new());
            }
            // App close/quit callbacks have no Ui, but the HWND is still live.
            let mut restore = active
                .recording
                .take()
                .is_some_and(|state| state.surface_applied);
            if let Some(mut state) = active.scroll.take() {
                state.stop();
                restore |= state.surface_applied;
            }
            if restore && !active.demo {
                let hwnd = windows::Win32::Foundation::HWND(active.overlay_hwnd as *mut _);
                let _ = platform::scroll_surface(hwnd, active.screen, None);
                let _ = platform::exclude_from_capture(hwnd, false);
            }
            drop(active.animation_pause);
            if active.foreground_hwnd != 0 {
                platform::restore_foreground(active.foreground_hwnd);
            }
        }
        #[cfg(not(windows))]
        {
            self.active = None;
        }
    }

    fn crop_area(&self) -> Result<(&ActiveCapture, CaptureRect, CaptureRect), String> {
        let a = self.active.as_ref().ok_or("截图会话已结束")?;
        let rect = a.selection.unwrap_or(CaptureRect {
            x: 0,
            y: 0,
            ..a.screen
        });

        let bounds = CaptureRect {
            x: a.screen.x.checked_add(rect.x).ok_or("选区横坐标越界")?,
            y: a.screen.y.checked_add(rect.y).ok_or("选区纵坐标越界")?,
            ..rect
        };
        Ok((a, rect, bounds))
    }
    pub fn composite_cropped(&self) -> Result<(RgbaImage, CaptureRect), String> {
        let (a, rect, bounds) = self.crop_area()?;
        let cropped = scene::crop_rgba(&a.base_image, rect)?;
        if !a.annotations.is_empty() {
            let local = annotations::translate_to_selection(&a.annotations.items, rect);
            return Ok((scene::render_scene_rgba(&cropped, &local)?, bounds));
        }
        Ok((cropped, bounds))
    }
    pub fn crop_for_pin(&self) -> Result<(RgbaImage, CaptureRect, Vec<CaptureAnnotation>), String> {
        let (a, rect, bounds) = self.crop_area()?;
        let cropped = scene::crop_rgba(&a.base_image, rect)?;
        let annotations = annotations::translate_to_selection(&a.annotations.items, rect);
        Ok((cropped, bounds, annotations))
    }

    pub fn attach_rgba_to_quick_ask(rgba: &RgbaImage) -> Result<SelectedAttachment, String> {
        let bytes = scene::encode_png(rgba)?;
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err("截图超过 8 MiB，请缩小选区".into());
        }
        Ok(SelectedAttachment {
            id: Uuid::new_v4().to_string(),
            size: bytes.len(),
            payload: Attachment {
                name: "截图.png".into(),
                kind: "image".into(),
                mime: "image/png".into(),
                data: STANDARD.encode(bytes),
            },
            preview: Some(scene::rgba_to_bitmap(rgba)?),
        })
    }

    // Transfer pixels only after all fallible work, so a failed pin can be retried.
    pub fn create_pin_from_rgba(
        &mut self,
        rgba: &mut RgbaImage,
        bounds: CaptureRect,
        annotations: Vec<CaptureAnnotation>,
        settings: &PublicSettings,
    ) -> Result<String, String> {
        let scale = self.active.as_ref().map_or(1., |active| active.scale);
        self.insert_pin(rgba, bounds, annotations, settings, scale)
    }

    fn insert_pin(
        &mut self,
        rgba: &mut RgbaImage,
        bounds: CaptureRect,
        annotations: Vec<CaptureAnnotation>,
        settings: &PublicSettings,
        scale: f64,
    ) -> Result<String, String> {
        // Mirror capture::pins::Pins::insert, including the last recoverable pin.
        let held = self.pins.iter().chain(self.closed.iter());
        if held.clone().count() >= 12
            || held
                .map(|p| p.rgba.len())
                .sum::<usize>()
                .saturating_add(rgba.len())
                > 256 * 1024 * 1024
        {
            return Err("贴图数量或内存已达上限，请先销毁部分贴图".into());
        }
        let id = Uuid::new_v4().to_string();
        self.pins.push(PinWindowState {
            scale: scale.max(1.),
            created_at: std::time::Instant::now(),
            color_picker_open: false,
            interaction: Default::default(),
            id: id.clone(),
            bitmap: scene::rgba_to_bitmap(rgba)?,
            rgba: std::mem::take(rgba),
            bounds,
            zoom: 1.,
            opacity: 1.,
            always_on_top: true,
            error: None,
            toolbar_visible: false,
            annotations_visible: true,
            tool: CaptureTool::Select,
            color: settings.capture.color.clone(),
            color_hex_draft: settings.capture.color.clone(),
            line_width: settings.capture.line_width,
            annotations: AnnotationHistory::new(annotations),
            selected_annotation: None,
        });
        self.pins_visible = true;
        Ok(id)
    }

    pub fn paste_or_restore_pin(&mut self, settings: &PublicSettings) -> Result<String, String> {
        if self.has_closed_pin() {
            self.restore_closed_pin()
        } else {
            self.paste_pin_from_clipboard(settings)
        }
    }

    pub fn paste_pin_from_clipboard(
        &mut self,
        settings: &PublicSettings,
    ) -> Result<String, String> {
        let mut rgba = surface::read_rgba_from_clipboard()?.ok_or("剪贴板中没有可用的图片")?;
        #[cfg(windows)]
        let (x, y, scale) = {
            let (x, y) = platform::cursor()?;
            let (_, screen, scale) = platform::screen_at(x, y)?;
            (
                (x - (rgba.width() / 2) as i32).max(screen.x),
                (y - (rgba.height() / 2) as i32).max(screen.y),
                scale,
            )
        };
        #[cfg(not(windows))]
        let (x, y, scale) = (0, 0, 1.);
        let bounds = CaptureRect {
            x,
            y,
            width: rgba.width(),
            height: rgba.height(),
        };
        self.insert_pin(&mut rgba, bounds, Vec::new(), settings, scale)
    }
    pub fn has_closed_pin(&self) -> bool {
        self.closed.is_some()
    }
    pub fn close_pin(&mut self, id: &str, destroy: bool) {
        if let Some(index) = self.pins.iter().position(|p| p.id == id) {
            let mut pin = self.pins.remove(index);
            if !destroy {
                pin.interaction = Default::default();
                pin.error = None;
                self.closed = Some(pin);
            }
        }
    }
    pub fn restore_closed_pin(&mut self) -> Result<String, String> {
        let mut pin = self.closed.take().ok_or("没有可恢复的贴图")?;
        pin.created_at = Instant::now();
        let id = pin.id.clone();
        self.pins.push(pin);
        self.pins_visible = true;
        Ok(id)
    }
    pub fn toggle_pins_visibility(&mut self) -> bool {
        self.pins_visible = !self.pins_visible;
        if self.pins_visible {
            for pin in &mut self.pins {
                pin.created_at = Instant::now();
            }
        }
        self.pins_visible
    }
}

#[cfg(windows)]
use popper_core::capture::scroll::stream::ScrollStream;
use popper_core::capture::{
    ScrollLayout, ScrollProgress, ScrollStatus,
    scroll::{ScrollStitcher, layout},
};
use std::time::Instant;

pub struct ScrollSessionState {
    pub selection: CaptureRect,
    pub layout: ScrollLayout,
    pub progress: ScrollProgress,
    pub preview_revision: u64,
    pub preview_bitmap: Option<cpui::Bitmap>,
    pub last_poll: Instant,
    pub stopped: bool,
    pub composed: Option<RgbaImage>,
    pub surface_applied: bool,
    #[cfg(windows)]
    target: usize,
    #[cfg(windows)]
    pub escape_down: bool,
    #[cfg(windows)]
    pub stream: Option<ScrollStream>,
    pub stitcher: Option<ScrollStitcher>,
}

#[cfg(windows)]
fn sample(
    screen: CaptureRect,
    selection: CaptureRect,
    target: usize,
    overlay: isize,
) -> Result<RgbaImage, String> {
    let foreground = platform::foreground();
    if foreground != target && foreground != overlay as usize {
        return Err("请回到原来的应用窗口后继续，或完成当前长图".into());
    }
    platform::capture_region(screen, selection)
}

impl ActiveCapture {
    pub fn begin_scroll(&mut self, ui: &cpui::Ui) -> Result<(), String> {
        let selection = self.selection.ok_or("请先选择滚动区域")?;
        if !self.annotations.is_empty() {
            return Err("请先清除标注".into());
        }
        let screen = self.screen;
        if !selection.valid_within(screen.width, screen.height)
            || selection.width < 32
            || selection.height < 96
        {
            return Err("请选择至少 32 × 96 像素的有效滚动区域".into());
        }
        let layout = layout::layout(screen.width, screen.height, self.scale, selection);
        let target = if self.demo {
            0
        } else {
            // Targets and selection share the monitor-local coordinate system.
            let x = selection.x + (selection.width / 2) as i32;
            let y = selection.y + (selection.height / 2) as i32;
            self.targets
                .iter()
                .zip(&self.target_handles)
                .find(|(window, _)| window.rect.contains(x, y))
                .map(|(_, &handle)| handle)
                .filter(|&handle| handle != 0)
                .ok_or("选区中没有可滚动的应用窗口")?
        };
        if !self.demo {
            surface::set_exclude_from_capture(ui, true)?;
            surface::apply_passthrough_hole(
                ui,
                screen,
                Some(selection),
                &[layout.panel, layout.toolbar],
            )?;
        }
        #[cfg(windows)]
        let first = if self.demo {
            scene::crop_rgba(&self.base_image, selection)?
        } else {
            self.overlay_hwnd = surface::hwnd_from_ui(ui).ok_or("截图窗口句柄不可用")?;
            platform::restore_foreground(target);
            platform::flush();
            platform::capture_region(screen, selection)?
        };
        #[cfg(not(windows))]
        let first = scene::crop_rgba(&self.base_image, selection)?;
        #[cfg(windows)]
        let (stream, stitcher, progress) = if !self.demo {
            let hwnd = self.overlay_hwnd;
            let stream = ScrollStream::start(
                first,
                move || sample(screen, selection, target, hwnd).map(Some),
                std::time::Duration::from_millis(8),
            )?;
            let progress = stream.snapshot();
            (Some(stream), None, progress)
        } else {
            let stitcher = ScrollStitcher::new(first)?;
            let progress = stitcher.progress(ScrollStatus::Unchanged);
            (None, Some(stitcher), progress)
        };
        #[cfg(not(windows))]
        let (stitcher, progress) = {
            let stitcher = ScrollStitcher::new(first)?;
            let progress = stitcher.progress(ScrollStatus::Unchanged);
            (Some(stitcher), progress)
        };
        self.scroll = Some(ScrollSessionState {
            selection,
            layout,
            progress,
            preview_revision: 0,
            preview_bitmap: None,
            last_poll: Instant::now(),
            stopped: false,
            composed: None,
            surface_applied: target != 0,
            #[cfg(windows)]
            target,
            #[cfg(windows)]
            escape_down: false,
            stitcher,
            #[cfg(windows)]
            stream,
        });
        self.error = None;
        Ok(())
    }

    pub fn finish_scroll(&mut self) -> Result<(), String> {
        let state = self.scroll.as_mut().ok_or("滚动截图已结束")?;
        if state.composed.is_some() {
            return Ok(());
        }
        #[cfg(windows)]
        if state.stream.is_some() && !platform::same_screen(self.screen, self.scale) {
            return Err("显示器布局已变化，请重新截图".into());
        }
        state.stop();
        if let Some(stitcher) = state.stitcher.take() {
            state.composed = Some(stitcher.compose());
        }
        #[cfg(windows)]
        if let Some(mut stream) = state.stream.take() {
            let frame = sample(
                self.screen,
                state.selection,
                state.target,
                self.overlay_hwnd,
            )
            .ok();
            state.composed = Some(stream.compose(frame));
            let preview = stream.preview();
            state.progress = preview.progress.clone();
            if state.preview_revision != state.progress.revision
                && let Ok(bitmap) = scene::rgba_to_bitmap(&preview.render(1024, 2048))
            {
                state.preview_bitmap = Some(bitmap);
                state.preview_revision = state.progress.revision;
            }
        }
        state
            .composed
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "长图合成失败".into())
    }
}

impl ScrollSessionState {
    pub fn stop(&mut self) {
        #[cfg(windows)]
        if let Some(stream) = &mut self.stream {
            stream.stop();
        }
        self.stopped = true;
    }

    pub fn poll(
        &mut self,
        _ui: &cpui::Ui,
        _screen: CaptureRect,
        _scale: f64,
    ) -> Result<(), String> {
        self.last_poll = Instant::now();
        #[cfg(windows)]
        if let Some(stream) = &self.stream {
            if !platform::same_screen(_screen, _scale) {
                return Err("显示器布局已变化，请重新截图".into());
            }
            if platform::foreground() != self.target && !surface::is_foreground(_ui) {
                return Err("请回到原来的应用窗口后继续，或完成当前长图".into());
            }
            self.progress = stream.progress()?;
        }
        if self.preview_bitmap.is_none() || self.progress.revision != self.preview_revision {
            let preview = if let Some(stitcher) = &self.stitcher {
                stitcher.preview()
            } else {
                #[cfg(windows)]
                {
                    self.stream.as_ref().ok_or("采集已结束")?.preview()
                }
                #[cfg(not(windows))]
                return Err("采集已结束".into());
            };
            self.preview_bitmap = Some(scene::rgba_to_bitmap(&preview.render(1024, 2048))?);
            self.preview_revision = preview.progress.revision;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use popper_core::capture::AnnotationTool;

    #[test]
    fn destroy_pin_skips_recovery_cache_while_normal_close_keeps_it() {
        let mut runtime = CaptureRuntime::default();
        let settings = PublicSettings::from_settings(&Default::default(), |_| false);
        let bounds = CaptureRect {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
        };
        let mut create = |id: &str| {
            let annotation = CaptureAnnotation {
                id: id.into(),
                tool: AnnotationTool::Text,
                points: vec![AnnotationPoint { x: 1., y: 1. }],
                text: Some(id.into()),
                color: "#ff0000".into(),
                width: 1.,
            };
            runtime
                .create_pin_from_rgba(
                    &mut RgbaImage::new(4, 4),
                    bounds,
                    vec![annotation],
                    &settings,
                )
                .unwrap()
        };
        let id1 = create("first");
        let id2 = create("second");
        runtime.close_pin(&id1, true);
        assert!(!runtime.has_closed_pin());
        runtime.close_pin(&id2, false);
        assert!(runtime.has_closed_pin());
        assert_eq!(runtime.restore_closed_pin().unwrap(), id2);
        let items = &runtime.pins[0].annotations.items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "second");
        assert_eq!(items[0].text.as_deref(), Some("second"));
    }
}
