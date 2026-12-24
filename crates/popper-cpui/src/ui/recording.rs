use crate::capture::{
    session::{ActiveCapture, CaptureMode},
    surface,
};
use cpui::{Color, FileDialog, FileDialogOutcome, Key, Rect, Ui};
use popper_core::capture::{CaptureRect, RecordingPhase as Phase, recording::timeline::Timeline};
#[cfg(windows)]
use popper_core::capture::{RecordingOptions, platform, recording::Recording};
use std::time::{Duration, Instant};

const SAVE: &str = "recording-save-mp4";

pub struct RecordingSessionState {
    selection: CaptureRect,
    toolbar: CaptureRect,
    audio: bool,
    cursor: bool,
    phase: Phase,
    elapsed_ms: u64,
    error: Option<String>,
    pub surface_applied: bool,
    saving: bool,
    #[cfg(windows)]
    last_screen_check: Instant,
    #[cfg(windows)]
    recorder: Option<Recording>,
    #[cfg(windows)]
    escape_down: bool,
    timeline: Option<Timeline>,
}

fn toolbar(screen: CaptureRect, r: CaptureRect, scale: f64) -> CaptureRect {
    let px = |n: f64| (n * scale).round() as u32;
    let margin = px(12.);
    let width = px(480.).min(screen.width.saturating_sub(2 * margin).max(1));
    let height = px(48.).min(screen.height.saturating_sub(2 * margin).max(1));
    let clamp = |pos: i32, available: u32| {
        let inset = margin.min(available / 2);
        pos.clamp(inset as i32, (available - inset) as i32)
    };
    let gap = px(8.) as i32;
    let bottom = r.y + r.height as i32;
    let below = bottom + gap;
    let y = if below <= screen.height.saturating_sub(height + margin) as i32 {
        below
    } else {
        bottom - height as i32 - gap
    };
    CaptureRect {
        x: clamp(
            r.x + r.width as i32 - width as i32,
            screen.width.saturating_sub(width),
        ),
        y: clamp(y, screen.height.saturating_sub(height)),
        width,
        height,
    }
}

#[cfg(windows)]
fn recovery_toolbar(screen: CaptureRect, scale: f64) -> CaptureRect {
    let mut bar = toolbar(screen, CaptureRect::default(), scale);
    bar.x = ((screen.width - bar.width) / 2) as i32;
    bar.y = ((12.0 * scale).round() as u32).min(screen.height.saturating_sub(bar.height)) as i32;
    bar
}

fn edges(r: CaptureRect, scale: f64) -> [CaptureRect; 4] {
    let border = (2.0 * scale).ceil().max(1.0) as u32;
    let top = CaptureRect {
        height: border,
        ..r
    };
    let left = CaptureRect { width: border, ..r };
    [
        top,
        CaptureRect {
            y: r.y + r.height as i32 - border as i32,
            ..top
        },
        left,
        CaptureRect {
            x: r.x + r.width as i32 - border as i32,
            ..left
        },
    ]
}

fn enter(ui: &Ui, active: &mut ActiveCapture) -> Result<(), String> {
    let selection = active.selection.ok_or("请先选择录屏区域")?;
    if !active.annotations.is_empty() {
        return Err("请先清除标注".into());
    }
    if !selection.valid_within(active.screen.width, active.screen.height)
        || selection.width < 32
        || selection.height < 32
    {
        return Err("请选择至少 32 × 32 像素的有效录屏区域".into());
    }
    if !active.demo {
        surface::set_exclude_from_capture(ui, true)?;
        #[cfg(windows)]
        {
            platform::flush();
            drop(active.animation_pause.take());
        }
    }
    let state = RecordingSessionState {
        selection,
        toolbar: toolbar(active.screen, selection, active.scale),
        audio: false,
        cursor: false,
        phase: Phase::Ready,
        elapsed_ms: 0,
        error: None,
        surface_applied: false,
        saving: false,
        timeline: None,
        #[cfg(windows)]
        last_screen_check: Instant::now(),
        #[cfg(windows)]
        escape_down: false,
        #[cfg(windows)]
        recorder: if active.demo {
            None
        } else {
            Some(Recording::prepare(active.screen, active.scale, selection)?)
        },
    };
    let state = active.recording.insert(state);
    if !active.demo {
        #[cfg(windows)]
        {
            active.overlay_hwnd = surface::hwnd_from_ui(ui).ok_or("录屏窗口句柄不可用")?;
        }
        let [top, bottom, left, right] = edges(selection, active.scale);
        surface::apply_keep_regions(
            ui,
            active.screen,
            &[top, bottom, left, right, state.toolbar],
        )?;
        #[cfg(windows)]
        {
            platform::restore_foreground(active.foreground_hwnd);
            platform::flush();
        }
    }
    state.surface_applied = true;
    Ok(())
}

fn restore(ui: &Ui, active: &mut ActiveCapture) {
    // Dropping Recording joins the worker and removes its private directory.
    active.recording = None;
    if !active.demo {
        surface::clear_passthrough_hole(ui);
        if let Err(e) = surface::set_exclude_from_capture(ui, false) {
            eprintln!("恢复录屏窗口失败：{e}");
        }
    }
    active.mode = CaptureMode::Frozen;
}

impl RecordingSessionState {
    fn running(&self) -> bool {
        matches!(self.phase, Phase::Recording | Phase::Paused)
    }
    fn poll(&mut self) {
        #[cfg(windows)]
        if let Some(rec) = &self.recorder {
            let status = rec.progress();
            self.phase = status.phase();
            self.elapsed_ms = status.elapsed_ms;
            if status.error.is_some() {
                self.error = status.error;
            }
        }
        if let Some(time) = &self.timeline {
            self.elapsed_ms = time.elapsed(Instant::now()).as_millis() as u64;
        }
    }
    fn primary(&mut self) -> Result<(), String> {
        self.error = None;
        let pause = self.phase == Phase::Recording;
        #[cfg(windows)]
        if let Some(rec) = &mut self.recorder {
            if self.phase == Phase::Ready {
                rec.start(RecordingOptions {
                    audio: self.audio,
                    cursor: self.cursor,
                })?;
            } else {
                rec.pause(pause)?;
            }
            self.poll();
            return Ok(());
        }
        let now = Instant::now();
        self.timeline
            .get_or_insert_with(|| Timeline::new(now))
            .set_paused(pause, now);
        self.phase = if pause {
            Phase::Paused
        } else {
            Phase::Recording
        };
        self.poll();
        Ok(())
    }
    fn stop(&mut self) {
        #[cfg(windows)]
        if let Some(rec) = &mut self.recorder {
            let result = rec.stop();
            self.poll();
            if let Err(e) = result {
                self.phase = Phase::Failed;
                self.error = Some(e);
            }
            return;
        }
        self.poll();
        self.timeline = None;
        self.phase = Phase::Stopped;
    }
    fn can_save(&self) -> bool {
        #[cfg(windows)]
        if self.phase == Phase::Failed {
            return self
                .recorder
                .as_ref()
                .is_some_and(|r| r.path().metadata().is_ok_and(|m| m.len() > 0));
        }
        self.running() || self.phase == Phase::Stopped
    }
    fn save(&self, path: &std::path::Path) -> Result<(), String> {
        #[cfg(windows)]
        if let Some(rec) = &self.recorder {
            use std::{fs::File, io};
            let source = rec.path();
            let mut input = File::open(&source).map_err(|e| e.to_string())?;
            if source.parent() == path.parent() {
                return Err("请选择录屏临时目录以外的位置".into());
            }
            let temp = path.with_file_name(format!(".popper-{}.tmp", uuid::Uuid::new_v4()));
            let mut output = File::create_new(&temp).map_err(|e| e.to_string())?;
            let result = io::copy(&mut input, &mut output).and_then(|_| output.sync_all());
            drop(output);
            return result
                .and_then(|_| popper_core::atomic_file::replace_file(&temp, path))
                .map_err(|e| {
                    let _ = std::fs::remove_file(temp);
                    e.to_string()
                });
        }
        let _ = path;
        Err("演示模式仅模拟计时，无法生成 MP4".into())
    }
}

enum EscapeEffect {
    Exit,
    Stop,
    Ignore,
}

fn handle_escape(phase: Phase) -> EscapeEffect {
    match phase {
        Phase::Ready => EscapeEffect::Exit,
        Phase::Recording | Phase::Paused => EscapeEffect::Stop,
        Phase::Stopped | Phase::Failed => EscapeEffect::Ignore,
    }
}

enum Action {
    Primary,
    Audio,
    Cursor,
    Save,
    Cancel,
}

fn controls(ui: &mut Ui, active: &ActiveCapture, s: &RecordingSessionState) -> Option<Action> {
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
    let bar = rect(s.toolbar);
    use super::capture_bar;
    use cpui::IconName as I;
    let (color, dot) = match s.phase {
        Phase::Paused => (0xe0a53b, 0xc38a20),
        _ => (0xef5350, 0xdf3535),
    };
    let (status, primary) = match s.phase {
        Phase::Ready => ("准备就绪", Some((I::Play, "开始", "开始录制"))),
        Phase::Recording => ("录制中", Some((I::Pause, "暂停", "暂停录制"))),
        Phase::Paused => ("已暂停", Some((I::Play, "继续", "继续录制"))),
        Phase::Stopped | Phase::Failed => ("已停止，可保存", None),
    };
    let status = if s.saving { "正在保存…" } else { status };
    let ready = s.phase == Phase::Ready;
    let hint = if ready {
        "点击开始录制 · Esc 退出"
    } else {
        "Esc 停止并保留录制"
    };
    let seconds = s.elapsed_ms / 1000;
    let mut action = None;
    ui.stack().size(w, h).children(|ui| {
        if active.demo {
            ui.image(&active.base_bitmap).size(
                active.screen.width as f32 * scale,
                active.screen.height as f32 * scale,
            );
        }
        ui.canvas(w, h).paint(|p| {
            if s.selection.width > 0 && s.selection.height > 0 {
                for edge in edges(s.selection, active.scale) {
                    p.rect(rect(edge), Color::hex(color));
                }
            }
        });
        let mut theme = capture_bar::theme();
        theme.font_size = 12.;
        ui.with_theme(theme, |ui| {
            capture_bar::surface(ui, bar, |ui| {
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.row()
                        .size(7, 7)
                        .rounded(4)
                        .bg(Color::hex(dot))
                        .children(|_| {});
                    ui.text(format!("{:02}:{:02}", seconds / 60, seconds % 60));
                    ui.text(s.error.as_deref().unwrap_or(status))
                        .w_fill()
                        .truncate()
                        .text_color(Color::hex(if s.error.is_some() {
                            0xb42318
                        } else {
                            0x171717
                        }))
                        .tooltip(s.error.as_deref().unwrap_or(hint));
                    if capture_bar::tool_button(
                        ui,
                        Some(if s.audio { I::Mic } else { I::MicOff }),
                        if s.audio {
                            "录音已开启：系统声音和麦克风 · 开始前设置"
                        } else {
                            "录音已关闭 · 开始前设置"
                        },
                        s.audio,
                        !ready || s.saving,
                        None,
                        None,
                    ) {
                        action = Some(Action::Audio);
                    }
                    if capture_bar::tool_button(
                        ui,
                        Some(I::Navigation),
                        if s.cursor {
                            "录制鼠标已开启 · 开始前设置"
                        } else {
                            "录制鼠标已关闭 · 开始前设置"
                        },
                        s.cursor,
                        !ready || s.saving,
                        None,
                        None,
                    ) {
                        action = Some(Action::Cursor);
                    }
                    if let Some((icon, label, tip)) = primary {
                        if capture_bar::labeled_tool_button(ui, icon, label, tip, false, s.saving) {
                            action = Some(Action::Primary);
                        }
                    }
                    let (icon, label, tip) = if ready {
                        (I::Stop, "完成", "开始录制后可完成并保存")
                    } else if s.running() {
                        (I::Stop, "完成", "停止并保存 · Esc 仅停止")
                    } else {
                        (I::Download, "保存", "保存 MP4")
                    };
                    if capture_bar::labeled_tool_button(
                        ui,
                        icon,
                        label,
                        tip,
                        false,
                        s.saving || !s.can_save(),
                    ) {
                        action = Some(Action::Save);
                    }
                    if capture_bar::tool_button(
                        ui,
                        Some(I::Close),
                        if ready {
                            "退出录屏准备"
                        } else {
                            "丢弃本次录制"
                        },
                        false,
                        s.saving,
                        None,
                        None,
                    ) {
                        action = Some(Action::Cancel);
                    }
                });
            });
        });
    });
    action
}

pub(crate) fn show(ui: &mut Ui, active: &mut ActiveCapture) {
    if active.recording.is_none() {
        if let Err(e) = enter(ui, active) {
            restore(ui, active);
            active.error = Some(e);
            ui.request_repaint_after(Duration::ZERO);
            return;
        }
    }
    let s = active.recording.as_mut().unwrap();
    if s.running() {
        s.poll();
        ui.request_repaint_after(Duration::from_millis(200));
    }
    #[cfg(windows)]
    if !active.demo && s.last_screen_check.elapsed() >= Duration::from_millis(400) {
        s.last_screen_check = Instant::now();
        if !platform::same_screen(active.screen, active.scale) {
            if s.phase == Phase::Ready {
                restore(ui, active);
                ui.request_close();
                return;
            }
            if s.running() {
                let message = "显示器布局已变化，录制已停止，请保存";
                if let Some(rec) = &mut s.recorder {
                    rec.interrupt(message);
                    s.poll();
                }
                s.error.get_or_insert_with(|| message.into());
            }
            match platform::fallback_screen().and_then(|(screen, scale)| {
                let bar = recovery_toolbar(screen, scale);
                surface::move_overlay_to_screen(ui, screen)?;
                surface::apply_keep_regions(ui, screen, &[bar])?;
                Ok((screen, scale, bar))
            }) {
                Ok((screen, scale, bar)) => {
                    active.screen = screen;
                    active.scale = scale;
                    s.selection = CaptureRect::default();
                    s.toolbar = bar;
                    ui.request_repaint_after(Duration::ZERO);
                }
                Err(e) => s.error = Some(e),
            }
        }
    }
    let escape = ui.take_key(Key::Escape);
    // Clicking through the overlay transfers keyboard focus to the desktop.
    #[cfg(windows)]
    let escape = if !active.demo {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
        let down = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } < 0;
        let pressed = (escape || down) && !s.escape_down;
        s.escape_down = down;
        ui.request_repaint_after(Duration::from_millis(32));
        pressed
    } else {
        escape
    };
    if s.saving {
        if let Some(outcome) = ui.file_dialog_outcome(SAVE) {
            s.saving = false;
            match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    if let Some(path) = paths.first() {
                        match s.save(path) {
                            Ok(()) => {
                                restore(ui, active);
                                ui.request_close();
                                return;
                            }
                            Err(e) => {
                                s.error = Some(format!("无法保存录屏，内容已保留，请重试：{e}"))
                            }
                        }
                    }
                }
                FileDialogOutcome::Cancelled => {}
                _ => s.error = Some("无法打开保存对话框".into()),
            }
        }
    } else if escape {
        match handle_escape(s.phase) {
            EscapeEffect::Exit => {
                restore(ui, active);
                ui.request_close();
                return;
            }
            EscapeEffect::Stop => s.stop(),
            EscapeEffect::Ignore => {}
        }
    }
    let Some(action) = controls(ui, active, active.recording.as_ref().unwrap()) else {
        return;
    };
    let s = active.recording.as_mut().unwrap();
    match action {
        Action::Audio => s.audio = !s.audio,
        Action::Cursor => s.cursor = !s.cursor,
        Action::Primary => {
            if let Err(e) = s.primary() {
                s.error = Some(e)
            }
        }
        Action::Cancel => {
            restore(ui, active);
            ui.request_close();
            return;
        }
        Action::Save => {
            s.error = None;
            if s.running() {
                s.stop();
            }
            if s.can_save() {
                s.saving = true;
                ui.show_file_dialog(
                    SAVE,
                    FileDialog::save_file()
                        .title("保存录屏")
                        .file_name("Popper-recording.mp4")
                        .filter("MP4 视频", &["mp4"]),
                );
            }
        }
    }
    ui.request_repaint_after(Duration::ZERO);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_effect_preserves_stopped_and_failed_recordings() {
        assert!(matches!(handle_escape(Phase::Ready), EscapeEffect::Exit));
        assert!(matches!(
            handle_escape(Phase::Recording),
            EscapeEffect::Stop
        ));
        assert!(matches!(handle_escape(Phase::Paused), EscapeEffect::Stop));
        assert!(matches!(
            handle_escape(Phase::Stopped),
            EscapeEffect::Ignore
        ));
        assert!(matches!(handle_escape(Phase::Failed), EscapeEffect::Ignore));
    }
}
