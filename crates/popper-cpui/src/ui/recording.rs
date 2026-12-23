use crate::capture::{
    session::{ActiveCapture, CaptureMode},
    surface,
};
use cpui::{Color, FileDialog, FileDialogOutcome, Key, Rect, Ui};
use popper_core::capture::{CaptureRect, RecordingPhase as Phase, recording::timeline::Timeline};
#[cfg(windows)]
use popper_core::capture::{RecordingOptions, recording::Recording};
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
    recorder: Option<Recording>,
    #[cfg(windows)]
    escape_down: bool,
    timeline: Option<Timeline>,
}

fn toolbar(screen: CaptureRect, r: CaptureRect, scale: f64) -> CaptureRect {
    let px = |n: f64| (n * scale).round() as u32;
    let width = px(520.).min(screen.width);
    let height = px(68.).min(screen.height);
    let gap = px(8.) as i32;
    let below = r.y + r.height as i32 + gap;
    let max_y = (screen.height - height) as i32;
    let above = r.y - gap - height as i32;
    let y = if below <= max_y || (above < 0 && below - max_y <= -above) {
        below
    } else {
        above
    };
    CaptureRect {
        x: (r.x + (r.width as i32 - width as i32) / 2).clamp(0, (screen.width - width) as i32),
        y: y.clamp(0, max_y),
        width,
        height,
    }
}

fn edges(r: CaptureRect) -> [CaptureRect; 4] {
    let top = CaptureRect { height: 3, ..r };
    let left = CaptureRect { width: 3, ..r };
    [
        top,
        CaptureRect {
            y: r.y + r.height as i32 - 3,
            ..top
        },
        left,
        CaptureRect {
            x: r.x + r.width as i32 - 3,
            ..left
        },
    ]
}

fn enter(ui: &Ui, active: &mut ActiveCapture) -> Result<(), String> {
    let selection = active.selection.ok_or("请先选择录屏区域")?;
    if !active.annotations.is_empty() {
        return Err("请先清除标注".into());
    }
    if selection.width < 32 || selection.height < 32 {
        return Err("录屏区域至少需要 32 × 32 像素".into());
    }
    #[cfg(windows)]
    drop(active.animation_pause.take());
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
        surface::set_exclude_from_capture(ui, true)?;
        #[cfg(windows)]
        {
            active.overlay_hwnd = surface::hwnd_from_ui(ui).ok_or("录屏窗口句柄不可用")?;
        }
        let [top, bottom, left, right] = edges(selection);
        surface::apply_keep_regions(
            ui,
            active.screen,
            &[top, bottom, left, right, state.toolbar],
        )?;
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
    let (color, status, primary) = match s.phase {
        Phase::Ready => (0x308aff, "准备就绪", "开始"),
        Phase::Recording => (0xff394f, "录制中", "暂停"),
        Phase::Paused => (0xffac20, "已暂停", "继续"),
        Phase::Stopped => (0x308aff, "已停止，可保存", "开始"),
        Phase::Failed => (0xef4444, "录制失败", "开始"),
    };
    let ready = s.phase == Phase::Ready;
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
            for edge in edges(s.selection) {
                p.rect(rect(edge), Color::hex(color));
            }
        });
        ui.column()
            .offset(bar.x, bar.y)
            .size(bar.w, bar.h)
            .bg_surface()
            .p(5)
            .gap(3)
            .children(|ui| {
                ui.row().items_center().gap(4).children(|ui| {
                    ui.text(format!("● {:02}:{:02}", seconds / 60, seconds % 60))
                        .text_color(Color::hex(color));
                    for (label, enabled, choice) in [
                        (primary, ready || s.running(), Action::Primary),
                        (
                            if s.audio { "录音 开" } else { "录音 关" },
                            ready,
                            Action::Audio,
                        ),
                        (
                            if s.cursor { "鼠标 开" } else { "鼠标 关" },
                            ready,
                            Action::Cursor,
                        ),
                        (
                            if s.running() {
                                "停止并保存"
                            } else {
                                "保存 MP4"
                            },
                            s.can_save(),
                            Action::Save,
                        ),
                        (if ready { "取消" } else { "丢弃" }, true, Action::Cancel),
                    ] {
                        if ui
                            .button(label)
                            .small()
                            .disabled(!enabled || s.saving)
                            .clicked()
                        {
                            action = Some(choice);
                        }
                    }
                });
                if let Some(error) = &s.error {
                    ui.text(error).text_color(Color::hex(0xdc2626));
                } else if s.saving {
                    ui.text("正在保存…");
                } else if ready {
                    ui.text("录音包含系统声音和麦克风 · 鼠标开关控制指针录制");
                } else if s.running() {
                    ui.text(format!("{status} · Esc 停止并保留视频"));
                } else {
                    ui.text(status);
                }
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
    let escape = ui.take_key(Key::Escape);
    // Clicking through the overlay transfers keyboard focus to the desktop.
    // Require a release between stopping and discarding the recording.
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
                            Err(e) => s.error = Some(format!("保存失败：{e}")),
                        }
                    }
                }
                FileDialogOutcome::Cancelled => {}
                _ => s.error = Some("无法打开保存对话框".into()),
            }
        }
    } else if escape {
        if s.running() {
            s.stop();
        } else {
            restore(ui, active);
            ui.request_close();
            return;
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
