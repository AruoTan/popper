use super::{scene, surface};
use crate::attachments::SelectedAttachment;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::RgbaImage;
#[cfg(windows)]
use popper_core::capture::{
    animations::{AnimationPause, WindowsSettings},
    platform,
};
use popper_core::{
    capture::{CaptureAnnotation, CaptureCandidate, CaptureRect, CaptureTarget, CaptureTool},
    models::PublicSettings,
    quick_ask::{Attachment, MAX_ATTACHMENT_BYTES},
};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    Frozen,
    Scrolling,
    Recording,
}

#[derive(Clone, Copy)]
pub enum Drag {
    Select((i32, i32)),
    Adjust {
        start: (i32, i32),
        rect: CaptureRect,
        handle: (i32, i32),
    },
    Text((i32, i32)),
    Draw,
}

pub struct ActiveCapture {
    pub recording: Option<crate::ui::recording::RecordingSessionState>,
    pub scroll: Option<ScrollSessionState>,
    pub demo: bool,
    pub drag: Option<Drag>,
    pub draft_annotation: Option<CaptureAnnotation>,
    pub text_draft: Option<(popper_core::capture::CapturePoint, String)>,
    pub color_format: popper_core::capture::CaptureColorFormat,
    pub shift_down: bool,
    pub color_notice: Option<std::time::Instant>,
    pub saving: bool,
    pub id: String,
    pub screen: CaptureRect,
    pub scale: f64,
    pub base_image: RgbaImage,
    pub base_bitmap: cpui::Bitmap,
    // Selection, targets and annotations use pixels relative to the monitor.
    pub selection: Option<CaptureRect>,
    pub targets: Vec<CaptureTarget>,
    pub hover_candidates: Vec<CaptureCandidate>,
    pub candidate_index: usize,
    pub tool: CaptureTool,
    pub color: String,
    pub line_width: u8,
    pub annotations: Vec<CaptureAnnotation>,
    pub redo_stack: Vec<CaptureAnnotation>,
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
    pub menu: Option<(f32, f32)>,
    pub moving: Option<(f32, f32)>,
    pub draft: Option<CaptureAnnotation>,
    pub text: Option<(popper_core::capture::AnnotationPoint, String)>,
    pub closing: bool,
    pub notice: Option<(&'static str, std::time::Instant)>,
}

pub struct PinWindowState {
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
    pub annotations_visible: bool,
    pub tool: CaptureTool,
    pub color: String,
    pub line_width: u8,
    pub annotations: Vec<CaptureAnnotation>,
    pub redo_stack: Vec<CaptureAnnotation>,
}

pub struct CaptureRuntime {
    pub active: Option<ActiveCapture>,
    pub pins: Vec<PinWindowState>,
    pub pins_visible: bool,
    closed: Option<PinWindowState>,
}
impl Default for CaptureRuntime {
    fn default() -> Self {
        Self {
            active: None,
            pins: vec![],
            pins_visible: true,
            closed: None,
        }
    }
}

fn demo_screen() -> (CaptureRect, f64, RgbaImage, Vec<CaptureTarget>) {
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
    (screen, 1., image, targets)
}

#[cfg(windows)]
fn native_screen() -> Result<(CaptureRect, f64, RgbaImage, Vec<CaptureTarget>), String> {
    let (monitor, screen, scale) = platform::screen()?;
    let mut windows = platform::windows();
    platform::snapshot_controls(&mut windows, screen);
    let local = |rect: CaptureRect| {
        rect.intersect(screen).map(|r| CaptureRect {
            x: r.x - screen.x,
            y: r.y - screen.y,
            ..r
        })
    };
    let targets = windows
        .into_iter()
        .filter_map(|w| {
            Some(CaptureTarget {
                rect: local(w.rect)?,
                label: w.title,
                controls: w
                    .controls
                    .into_iter()
                    .filter_map(|c| {
                        Some(CaptureCandidate {
                            rect: local(c.rect)?,
                            ..c
                        })
                    })
                    .collect(),
            })
        })
        .collect();
    let image = monitor.capture_image().map_err(|e| e.to_string())?;
    if image.dimensions() != (screen.width, screen.height) {
        return Err("屏幕尺寸已变化，请重新截图".into());
    }
    Ok((screen, scale, image, targets))
}

impl CaptureRuntime {
    pub fn start_capture(&mut self, settings: &PublicSettings, demo: bool) -> Result<(), String> {
        if self.active.is_some() {
            return Err("正在截图".into());
        }
        #[cfg(windows)]
        let foreground_hwnd = if demo { 0 } else { platform::foreground() };
        #[cfg(windows)]
        let (screen, scale, base_image, targets) = if demo {
            demo_screen()
        } else {
            native_screen()?
        };
        #[cfg(not(windows))]
        let (screen, scale, base_image, targets) = { demo_screen() };
        let base_bitmap = scene::rgba_to_bitmap(&base_image)?;
        self.active = Some(ActiveCapture {
            recording: None,
            scroll: None,
            demo: demo || cfg!(not(windows)),
            id: Uuid::new_v4().to_string(),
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
            color_notice: None,
            saving: false,
            targets,
            hover_candidates: vec![],
            candidate_index: 0,
            tool: CaptureTool::Select,
            color: settings.capture.color.clone(),
            line_width: settings.capture.line_width,
            annotations: vec![],
            redo_stack: vec![],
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

    pub fn composite_cropped(&self) -> Result<(RgbaImage, CaptureRect), String> {
        let a = self.active.as_ref().ok_or("截图会话已结束")?;
        let rect = a.selection.unwrap_or(CaptureRect {
            x: 0,
            y: 0,
            ..a.screen
        });
        let image = scene::render_scene_rgba(&a.base_image, &a.annotations);
        let cropped = scene::crop_rgba(&image, rect)?;
        let bounds = CaptureRect {
            x: a.screen.x.checked_add(rect.x).ok_or("选区横坐标越界")?,
            y: a.screen.y.checked_add(rect.y).ok_or("选区纵坐标越界")?,
            ..rect
        };
        Ok((cropped, bounds))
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
        settings: &PublicSettings,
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
            return Err("贴图数量或内存已达上限，请先关闭部分贴图".into());
        }
        let id = Uuid::new_v4().to_string();
        self.pins.push(PinWindowState {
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
            line_width: settings.capture.line_width,
            annotations: vec![],
            redo_stack: vec![],
        });
        self.pins_visible = true;
        Ok(id)
    }

    pub fn paste_pin_from_clipboard(
        &mut self,
        settings: &PublicSettings,
    ) -> Result<String, String> {
        let mut rgba = surface::read_rgba_from_clipboard()?.ok_or("剪贴板中没有可用的图片")?;
        #[cfg(windows)]
        let (x, y) = platform::cursor()?;
        #[cfg(not(windows))]
        let (x, y) = (0, 0);
        let bounds = CaptureRect {
            x,
            y,
            width: rgba.width(),
            height: rgba.height(),
        };
        self.create_pin_from_rgba(&mut rgba, bounds, settings)
    }
    pub fn has_closed_pin(&self) -> bool {
        self.closed.is_some()
    }
    pub fn close_pin(&mut self, id: &str) {
        if let Some(index) = self.pins.iter().position(|p| p.id == id) {
            let mut pin = self.pins.remove(index);
            pin.interaction = Default::default();
            pin.error = None;
            self.closed = Some(pin);
        }
    }
    pub fn restore_closed_pin(&mut self) -> Result<String, String> {
        let pin = self.closed.take().ok_or("没有可恢复的贴图")?;
        let id = pin.id.clone();
        self.pins.push(pin);
        self.pins_visible = true;
        Ok(id)
    }
    pub fn toggle_pins_visibility(&mut self) -> bool {
        self.pins_visible = !self.pins_visible;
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
    pub fn begin_scroll(&mut self) -> Result<(), String> {
        let selection = self.selection.ok_or("请先选择滚动区域")?;
        if !self.annotations.is_empty() {
            return Err("请先清除标注".into());
        }
        let first = scene::crop_rgba(&self.base_image, selection)?;
        let screen = self.screen;
        let layout = layout::layout(screen.width, screen.height, self.scale, selection);
        #[cfg(windows)]
        let (stream, stitcher, progress) = if !self.demo {
            let target = self.foreground_hwnd;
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
            surface_applied: false,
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
        state.stop();
        if let Some(stitcher) = state.stitcher.take() {
            state.composed = Some(stitcher.compose());
        }
        #[cfg(windows)]
        if let Some(mut stream) = state.stream.take() {
            let frame = sample(
                self.screen,
                state.selection,
                self.foreground_hwnd,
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

    pub fn poll(&mut self) -> Result<(), String> {
        self.last_poll = Instant::now();
        #[cfg(windows)]
        if let Some(stream) = &self.stream {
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
