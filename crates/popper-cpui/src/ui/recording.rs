use crate::capture::{
    session::{ActiveCapture, CaptureMode},
    surface,
};
use cpui::{Color, CursorIcon, FileDialog, FileDialogOutcome, IconName, Key, Rect, Ui};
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
    confirm_discard: bool,
    #[cfg(windows)]
    last_error_present: bool,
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
    let width = px(432.).min(screen.width.saturating_sub(2 * margin).max(1));
    let height = px(44.).min(screen.height.saturating_sub(2 * margin).max(1));
    let clamp = |pos: i32, available: u32| {
        let inset = margin.min(available / 2);
        pos.clamp(inset as i32, (available - inset) as i32)
    };
    let gap = px(10.) as i32;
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
        confirm_discard: false,
        timeline: None,
        #[cfg(windows)]
        last_error_present: false,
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
    ConfirmDiscard,
    DismissError,
}

fn error_banner_rect(screen: CaptureRect, bar: CaptureRect, scale: f64) -> CaptureRect {
    let px = |n: f64| (n * scale).round() as u32;
    let height = px(44.).min(screen.height.saturating_sub(px(16.)).max(1));
    let gap = px(6.) as i32;
    let above = bar.y - gap - height as i32;
    let y = if above >= px(8.) as i32 {
        above
    } else {
        (bar.y + bar.height as i32 + gap).min(screen.height.saturating_sub(height + px(8.)) as i32)
    };
    CaptureRect {
        x: bar.x,
        y: y.max(0),
        width: bar.width,
        height,
    }
}

fn hud_icon_button(
    ui: &mut Ui,
    icon: IconName,
    label: &str,
    active: bool,
    danger_hover: bool,
    disabled: bool,
) -> bool {
    let mut t = ui.theme();
    let accent = Color::hex(0x3b82f6);
    let danger = Color::hex(0xef4444);
    t.control_height = 30.;
    t.radius = 6.;
    t.foreground = if active {
        Color::hex(0x93c5fd)
    } else {
        Color::hex(0xb4bcc8)
    };
    t.muted = if danger_hover {
        danger.alpha(0.22)
    } else if active {
        accent.alpha(0.30)
    } else {
        Color::hex(0xffffff).alpha(0.10)
    };
    t.disabled_opacity = 0.35;
    let bg = if active {
        accent.alpha(0.22)
    } else {
        Color::hex(0xffffff).alpha(0.)
    };
    let border = if active {
        Color::hex(0x60a5fa).alpha(0.45)
    } else {
        Color::hex(0xffffff).alpha(0.)
    };
    ui.with_theme(t, |ui| {
        let mut row = ui
            .row()
            .size(30, 30)
            .rounded(6)
            .items_center()
            .justify_center()
            .bg(bg)
            .border(1, border);
        if !disabled {
            row = row.hover(|s| s.bg(t.muted));
        }
        row.children(|ui| {
            let response = ui
                .button(label)
                .icon(icon)
                .icon_only()
                .ghost()
                .w(30)
                .disabled(disabled)
                .tooltip(label)
                .response();
            if response.hovered() && !disabled {
                ui.set_cursor(CursorIcon::Pointer);
            }
            !disabled && response.clicked()
        })
    })
}

#[derive(Clone, Copy)]
enum HudPillTone {
    Crimson,
    Blue,
    Subtle,
}

fn hud_pill_button(
    ui: &mut Ui,
    icon: IconName,
    label: &str,
    tone: HudPillTone,
    disabled: bool,
) -> bool {
    let (bg, hover_bg, border, fg) = match tone {
        HudPillTone::Crimson => (
            Color::hex(0xef4444),
            Color::hex(0xdc2626),
            Color::hex(0xf87171).alpha(0.35),
            Color::hex(0xffffff),
        ),
        HudPillTone::Blue => (
            Color::hex(0x2563eb),
            Color::hex(0x1d4ed8),
            Color::hex(0x60a5fa).alpha(0.35),
            Color::hex(0xffffff),
        ),
        HudPillTone::Subtle => (
            Color::hex(0xffffff).alpha(0.10),
            Color::hex(0xffffff).alpha(0.17),
            Color::hex(0xffffff).alpha(0.12),
            Color::hex(0xf3f4f6),
        ),
    };
    let mut t = ui.theme();
    t.control_height = 30.;
    t.font_size = 12.;
    t.radius = 6.;
    t.foreground = fg;
    t.muted = hover_bg;
    t.disabled_opacity = 0.40;
    ui.with_theme(t, |ui| {
        let mut row = ui
            .row()
            .h(30)
            .rounded(6)
            .items_center()
            .justify_center()
            .bg(bg)
            .border(1, border);
        if !disabled {
            row = row.hover(|s| s.bg(hover_bg));
        }
        row.children(|ui| {
            let response = ui
                .button(label)
                .icon(icon)
                .ghost()
                .disabled(disabled)
                .response();
            if response.hovered() && !disabled {
                ui.set_cursor(CursorIcon::Pointer);
            }
            !disabled && response.clicked()
        })
    })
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
    let (border_hex, dot_hex, status_fg, badge_text) = match s.phase {
        Phase::Ready => (0x60a5fa, 0x60a5fa, Color::hex(0xcbd5e1), "准备"),
        Phase::Recording => (0xef4444, 0xef4444, Color::hex(0xcbd5e1), "录制中"),
        Phase::Paused => (0xf59e0b, 0xf59e0b, Color::hex(0xcbd5e1), "已暂停"),
        Phase::Stopped => (0x22c55e, 0x22c55e, Color::hex(0xcbd5e1), "已停止"),
        Phase::Failed => (0xef4444, 0xf87171, Color::hex(0xfca5a5), "已中断"),
    };
    let badge_text = if s.saving { "保存中" } else { badge_text };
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
            if s.selection.width > 0 && s.selection.height > 0 {
                for edge in edges(s.selection, active.scale) {
                    p.rect(rect(edge), Color::hex(border_hex));
                }
            }
        });
        ui.with_theme(cpui::Theme::dark(), |ui| {
            if let Some(err) = s.error.as_deref() {
                let err_rect = rect(error_banner_rect(active.screen, s.toolbar, active.scale));
                ui.row()
                    .offset(err_rect.x, err_rect.y)
                    .size(err_rect.w, err_rect.h)
                    .px(10)
                    .py(6)
                    .gap(6)
                    .items_center()
                    .bg(Color::hex(0x742732).alpha(0.96))
                    .border(1, Color::hex(0xf87171).alpha(0.45))
                    .rounded(8)
                    .children(|ui| {
                        ui.icon(IconName::Warning)
                            .size(14)
                            .text_color(Color::hex(0xfca5a5));
                        ui.text(err)
                            .w_fill()
                            .text_size(12)
                            .text_color(Color::hex(0xfff0f0));
                        if hud_icon_button(ui, IconName::Close, "关闭错误提示", false, false, false)
                        {
                            action = Some(Action::DismissError);
                        }
                    });
            }
            ui.row()
                .offset(bar.x, bar.y)
                .size(bar.w, bar.h)
                .px(6)
                .gap(10)
                .items_center()
                .bg(Color::hex(0x16181f).alpha(0.95))
                .border(1, Color::hex(0xffffff).alpha(0.13))
                .rounded(12)
                .children_with_response(|ui| {
                    // Left: static status dot + tabular timer + compact status pill
                    ui.row().w_fill().items_center().gap(7).children(|ui| {
                        ui.row()
                            .size(8, 8)
                            .rounded_full()
                            .bg(Color::hex(dot_hex))
                            .children(|_| {});
                        ui.text(format!("{:02}:{:02}", seconds / 60, seconds % 60))
                            .text_size(13.5)
                            .font_semibold()
                            .tabular_nums(true)
                            .text_color(Color::hex(0xf8fafc));
                        ui.text(badge_text)
                            .text_size(12)
                            .font_medium()
                            .text_color(status_fg);
                    });
                    // Middle: pre-recording audio & cursor toggles
                    ui.row().items_center().gap(4).children(|ui| {
                        if hud_icon_button(
                            ui,
                            if s.audio {
                                IconName::Mic
                            } else {
                                IconName::MicOff
                            },
                            if s.audio {
                                "关闭录音"
                            } else {
                                "开启录音"
                            },
                            s.audio,
                            false,
                            !ready || s.saving,
                        ) {
                            action = Some(Action::Audio);
                        }
                        if hud_icon_button(
                            ui,
                            IconName::Mouse,
                            if s.cursor {
                                "隐藏鼠标光标"
                            } else {
                                "录制鼠标光标"
                            },
                            s.cursor,
                            false,
                            !ready || s.saving,
                        ) {
                            action = Some(Action::Cursor);
                        }
                    });
                    // Right: phase-specific primary/finish/discard controls
                    ui.row().items_center().gap(6).children(|ui| {
                        if !s.confirm_discard {
                            match s.phase {
                                Phase::Ready => {
                                    if hud_pill_button(
                                        ui,
                                        IconName::Play,
                                        "开始",
                                        HudPillTone::Blue,
                                        s.saving,
                                    ) {
                                        action = Some(Action::Primary);
                                    }
                                }
                                Phase::Recording => {
                                    if hud_pill_button(
                                        ui,
                                        IconName::Pause,
                                        "暂停",
                                        HudPillTone::Subtle,
                                        s.saving,
                                    ) {
                                        action = Some(Action::Primary);
                                    }
                                    if hud_pill_button(
                                        ui,
                                        IconName::Stop,
                                        "停止并保存",
                                        HudPillTone::Blue,
                                        s.saving || !s.can_save(),
                                    ) {
                                        action = Some(Action::Save);
                                    }
                                }
                                Phase::Paused => {
                                    if hud_pill_button(
                                        ui,
                                        IconName::Play,
                                        "继续",
                                        HudPillTone::Subtle,
                                        s.saving,
                                    ) {
                                        action = Some(Action::Primary);
                                    }
                                    if hud_pill_button(
                                        ui,
                                        IconName::Stop,
                                        "停止并保存",
                                        HudPillTone::Blue,
                                        s.saving || !s.can_save(),
                                    ) {
                                        action = Some(Action::Save);
                                    }
                                }
                                Phase::Stopped | Phase::Failed => {
                                    if hud_pill_button(
                                        ui,
                                        IconName::Download,
                                        "保存",
                                        HudPillTone::Blue,
                                        s.saving || !s.can_save(),
                                    ) {
                                        action = Some(Action::Save);
                                    }
                                }
                            }
                        } else if hud_pill_button(
                            ui,
                            IconName::Trash,
                            "确认放弃",
                            HudPillTone::Crimson,
                            s.saving,
                        ) {
                            action = Some(Action::ConfirmDiscard);
                        }
                        if hud_icon_button(
                            ui,
                            IconName::Close,
                            if s.confirm_discard {
                                "取消放弃"
                            } else if ready {
                                "关闭"
                            } else {
                                "放弃录屏"
                            },
                            false,
                            !ready && !s.confirm_discard,
                            s.saving,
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
                let mut regions = vec![bar];
                if s.error.is_some() {
                    regions.push(error_banner_rect(screen, bar, scale));
                }
                surface::apply_keep_regions(ui, screen, &regions)?;
                Ok((screen, scale, bar))
            }) {
                Ok((screen, scale, bar)) => {
                    active.screen = screen;
                    active.scale = scale;
                    s.selection = CaptureRect::default();
                    s.toolbar = bar;
                    s.last_error_present = s.error.is_some();
                    ui.request_repaint_after(Duration::ZERO);
                }
                Err(e) => s.error = Some(e),
            }
        }
    }
    #[cfg(windows)]
    if !active.demo && s.last_error_present != s.error.is_some() {
        let mut regions = Vec::with_capacity(6);
        if s.selection.width > 0 && s.selection.height > 0 {
            regions.extend(edges(s.selection, active.scale));
        }
        regions.push(s.toolbar);
        if s.error.is_some() {
            regions.push(error_banner_rect(active.screen, s.toolbar, active.scale));
        }
        if surface::apply_keep_regions(ui, active.screen, &regions).is_ok() {
            s.last_error_present = s.error.is_some();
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
        if s.confirm_discard {
            s.confirm_discard = false;
            ui.request_repaint();
        } else {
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
    }
    let Some(action) = controls(ui, active, active.recording.as_ref().unwrap()) else {
        return;
    };
    let s = active.recording.as_mut().unwrap();
    match action {
        Action::Audio => {
            s.confirm_discard = false;
            s.audio = !s.audio;
        }
        Action::Cursor => {
            s.confirm_discard = false;
            s.cursor = !s.cursor;
        }
        Action::Primary => {
            s.confirm_discard = false;
            if let Err(e) = s.primary() {
                s.error = Some(e)
            }
        }
        Action::Cancel => {
            if s.phase != Phase::Ready && !s.confirm_discard {
                s.confirm_discard = true;
            } else if s.confirm_discard {
                s.confirm_discard = false;
            } else {
                restore(ui, active);
                ui.request_close();
                return;
            }
        }
        Action::ConfirmDiscard => {
            restore(ui, active);
            ui.request_close();
            return;
        }
        Action::DismissError => {
            s.error = None;
        }
        Action::Save => {
            s.confirm_discard = false;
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
