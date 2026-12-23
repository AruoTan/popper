use std::process::Command;
pub const ICON: &[u8] = include_bytes!("../../../assets/app/png/popper-app-256x256.png");
fn base(title: &str) -> cpui::Options {
    let opts = cpui::Options::new(title).app_id(crate::desktop::ID);
    match cpui::Bitmap::from_png(ICON) {
        Ok(icon) => opts.icon(icon),
        Err(_) => opts,
    }
}
pub fn platform_name() -> &'static str {
    std::env::consts::OS
}
pub fn open_external_url(url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !url
            .to_ascii_lowercase()
            .starts_with(&format!("{}://", parsed.scheme()))
        || parsed.host().is_none()
    {
        return Err("仅支持 HTTP 和 HTTPS 链接".into());
    }
    let tool = match platform_name() {
        "macos" => "open",
        "windows" => "explorer",
        _ => "xdg-open",
    };
    let mut child = Command::new(tool)
        .arg(parsed.as_str())
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
pub fn copy_to_clipboard(ui: Option<&mut cpui::Ui<'_>>, text: &str) -> Result<(), String> {
    popper_core::clipboard::write_text(text).or_else(|e| {
        if let Some(ui) = ui {
            ui.copy_text(text);
            return Ok(());
        }
        #[cfg(target_os = "linux")]
        return copy_linux_clipboard(text).map_err(|err| format!("{e}；{err}"));
        #[cfg(not(target_os = "linux"))]
        Err(e)
    })
}

#[cfg(target_os = "linux")]
fn copy_linux_clipboard(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;

    let mut errors = Vec::new();
    for (program, args) in [
        ("wl-copy", &[][..]),
        ("xclip", &["-selection", "clipboard"][..]),
        ("xsel", &["--clipboard", "--input"][..]),
    ] {
        let mut child = match Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(err) => {
                errors.push(format!("{program} 启动失败：{err}"));
                continue;
            }
        };
        let written = child.stdin.take().unwrap().write_all(text.as_bytes());
        // 即使写入失败，也要在关闭 stdin 后回收子进程。
        match (written, child.wait()) {
            (_, Err(err)) => errors.push(format!("等待 {program} 退出失败：{err}")),
            (_, Ok(status)) if !status.success() => {
                errors.push(format!("{program} 退出异常：{status}"))
            }
            (Err(err), _) => errors.push(format!("写入 {program} 失败：{err}")),
            (Ok(()), Ok(_)) => return Ok(()),
        }
    }
    Err(format!("Linux 剪贴板写入失败：{}", errors.join("；")))
}
pub fn play_audio_bytes(bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("音频为空".into());
    }
    let data = bytes.to_vec();
    std::thread::Builder::new()
        .name("audio".into())
        .spawn(move || play_audio(data))
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn play_audio(data: Vec<u8>) {
    use std::io::Write;
    let ext = if data.starts_with(b"RIFF") {
        "wav"
    } else {
        "mp3"
    };
    let path = std::env::temp_dir().join(format!("popper-{}.{ext}", uuid::Uuid::new_v4()));
    let mut file = match std::fs::File::create_new(&path) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    let written = file.write_all(&data);
    drop(file);
    let players: &[(&str, &[&str])] = match platform_name() {
        "macos" => &[("afplay", &[])],
        "windows" => &[(
            "powershell.exe",
            &[
                "-NoProfile",
                "-STA",
                "-Command",
                r#"Add-Type -AssemblyName PresentationCore; $p=New-Object System.Windows.Media.MediaPlayer; $p.Open([uri]$env:POPPER_AUDIO); $p.Play(); for($i=0;$i -lt 100 -and !$p.NaturalDuration.HasTimeSpan;$i++){Start-Sleep -Milliseconds 100}; Start-Sleep -Milliseconds ([int]$p.NaturalDuration.TimeSpan.TotalMilliseconds); $p.Close()"#,
            ],
        )],
        _ => &[
            ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "error"]),
            ("mpv", &["--no-video"]),
            ("aplay", &[]),
            ("paplay", &[]),
        ],
    };
    if written.is_err()
        || !players.iter().any(|(program, args)| {
            let mut cmd = Command::new(program);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            cmd.stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            cmd.args(*args);
            if cfg!(windows) {
                cmd.env("POPPER_AUDIO", &path);
            } else {
                cmd.arg(&path);
            }
            cmd.status().is_ok_and(|s| s.success())
        })
    {
        eprintln!("词典音频播放失败")
    }
    if let Err(e) = std::fs::remove_file(path) {
        eprintln!("{e}")
    }
}
pub fn window_options(title: &str, toolbar: bool) -> cpui::Options {
    if toolbar {
        toolbar_window_options(title)
    } else {
        base(title)
    }
}
pub fn toolbar_window_options(title: &str) -> cpui::Options {
    base(title)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .resizable(false)
}
pub fn quick_ask_window_options() -> cpui::Options {
    toolbar_window_options("快捷提问")
        .focused(true)
        .size(560, 236)
}
pub fn result_window_options(title: &str, pinned: bool, size: (f32, f32)) -> cpui::Options {
    base(title)
        .decorations(false)
        .transparent(true)
        .always_on_top(pinned)
        .resizable(true)
        .min_size(400, 260)
        .size(size.0, size.1)
}
pub fn settings_window_options() -> cpui::Options {
    base("Popper 设置")
        .resizable(true)
        .min_size(840, 560)
        .size(1020, 680)
        .centered()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowPlacement {
    FollowCursor(f64, f64),
    AroundCenter(f64, f64),
    CenterOnPoint(Option<(f64, f64)>),
    QuickAskOnPoint(Option<(f64, f64)>),
}
impl WindowPlacement {
    fn anchor(self) -> Option<(f64, f64)> {
        match self {
            Self::FollowCursor(x, y) | Self::AroundCenter(x, y) => Some((x, y)),
            Self::CenterOnPoint(p) | Self::QuickAskOnPoint(p) => p.or_else(current_cursor_position),
        }
    }
}

fn clamp_position(
    (x, y): (f64, f64),
    (w, h): (f64, f64),
    [l, t, r, b]: [f64; 4],
    scale: f64,
) -> (f64, f64) {
    let margin = 8. * scale;
    (
        x.clamp(l + margin, (r - w - margin).max(l + margin)),
        y.clamp(t + margin, (b - h - margin).max(t + margin)),
    )
}

fn toolbar_placement(
    cx: f64,
    cy: f64,
    size @ (w, h): (f64, f64),
    area: [f64; 4],
    scale: f64,
) -> (f64, f64) {
    let offset = 10. * scale;
    let y = if cy + offset + h > area[3] - 8. * scale {
        cy - h - offset
    } else {
        cy + offset
    };
    clamp_position((cx - w / 2., y), size, area, scale)
}

fn window_placement(
    placement: WindowPlacement,
    size @ (w, h): (f64, f64),
    area @ [l, t, r, b]: [f64; 4],
    scale: f64,
) -> (f64, f64) {
    let center_x = l + (r - l - w) / 2.;
    let pos = match placement {
        WindowPlacement::FollowCursor(x, y) => (x - w * 0.20, y - h * 0.20),
        WindowPlacement::AroundCenter(x, y) => (x - w / 2., y - h / 2.),
        WindowPlacement::CenterOnPoint(_) => (center_x, t + (b - t - h) / 2.),
        WindowPlacement::QuickAskOnPoint(_) => (center_x, t + (b - t - h) * 0.34),
    };
    clamp_position(pos, size, area, scale)
}

use parking_lot::Mutex;
static LAST_POSITION: Mutex<Option<[f64; 4]>> = Mutex::new(None);
pub fn reset_toolbar_position() {
    *LAST_POSITION.lock() = None;
}
pub fn clear_toolbar_native() {
    reset_toolbar_position();
    native::clear();
}
pub use native::{
    configure_floating_window, current_cursor_position, point_inside_toolbar,
    position_toolbar_at_cursor, position_window_at, sync_toolbar_native, window_center,
};

#[cfg(not(windows))]
mod native {
    use super::*;
    pub fn configure_floating_window(_ui: &mut cpui::Ui<'_>, _resizable: bool) {}

    static TOOLBAR_LOGICAL_RECT: Mutex<Option<(f32, f32, f32, f32)>> = Mutex::new(None);
    pub fn clear() {
        *TOOLBAR_LOGICAL_RECT.lock() = None;
    }
    pub fn sync_toolbar_native(ui: &cpui::Ui<'_>, _input_mode: bool) {
        let (w, h) = ui.window_size();
        *TOOLBAR_LOGICAL_RECT.lock() = ui.window_position().map(|(x, y)| (x, y, w, h));
    }
    pub fn point_inside_toolbar(x: f64, y: f64) -> bool {
        TOOLBAR_LOGICAL_RECT.lock().is_some_and(|(l, t, w, h)| {
            x >= l as f64 && x <= (l + w) as f64 && y >= t as f64 && y <= (t + h) as f64
        })
    }
    pub fn current_cursor_position() -> Option<(f64, f64)> {
        None
    }
    pub fn window_center(ui: &cpui::Ui<'_>) -> Option<(f64, f64)> {
        let (x, y) = ui.window_position()?;
        let (w, h) = ui.window_size();
        Some(((x + w / 2.) as f64, (y + h / 2.) as f64))
    }
    fn work_area(ui: &cpui::Ui<'_>, anchor: Option<(f64, f64)>) -> Option<[f64; 4]> {
        let monitors = ui.monitors();
        let m = if let Some((x, y)) = anchor {
            monitors.iter().min_by(|a, b| {
                let distance = |m: &cpui::Monitor| {
                    let r = m.bounds;
                    let (x, y) = (x as f32, y as f32);
                    (x - x.clamp(r.x, r.x + r.w)).hypot(y - y.clamp(r.y, r.y + r.h))
                };
                distance(a).total_cmp(&distance(b))
            })
        } else {
            monitors
                .iter()
                .find(|m| m.primary)
                .or_else(|| monitors.first())
        }?;
        let r = m.work_area;
        Some([r.x, r.y, r.x + r.w, r.y + r.h].map(f64::from))
    }
    pub fn position_toolbar_at_cursor(ui: &mut cpui::Ui<'_>, x: f64, y: f64) {
        let (w, h) = ui.window_size();
        let key = [x, y, w.into(), h.into()];
        if *LAST_POSITION.lock() == Some(key) {
            return;
        }
        let Some(area) = work_area(ui, Some((x, y))) else {
            return;
        };
        let (px, py) = toolbar_placement(x, y, (w.into(), h.into()), area, 1.);
        ui.set_window_position(px as f32, py as f32);
        *LAST_POSITION.lock() = Some(key);
    }
    pub fn position_window_at(ui: &mut cpui::Ui<'_>, placement: WindowPlacement) -> bool {
        let (w, h) = ui.window_size();
        if w <= 0. || h <= 0. {
            return false;
        }
        let Some(area) = work_area(ui, placement.anchor()) else {
            return false;
        };
        let (x, y) = window_placement(placement, (w.into(), h.into()), area, 1.);
        ui.set_window_position(x as f32, y as f32);
        true
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::*,
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    };

    const FLOATING_SUBCLASS: usize = 0x706f_7066;

    unsafe extern "system" fn floating_window_subclass(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid: usize,
        dwrefdata: usize,
    ) -> LRESULT {
        unsafe {
            match msg {
                WM_NCHITTEST if dwrefdata != 0 => {
                    let hit = DefSubclassProc(hwnd, msg, wparam, lparam);
                    let mut rect = RECT::default();
                    if hit != LRESULT(HTCLIENT as isize) || GetWindowRect(hwnd, &mut rect).is_err()
                    {
                        return hit;
                    }
                    let x = (lparam.0 & 0xffff) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
                    let scale =
                        windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                    // Include the 10px shadow and 4px inside the card.
                    let edge = (14.0 * scale).round() as i32;
                    let corner = (24.0 * scale).round() as i32;
                    let rel_x = x - rect.left;
                    let rel_y = y - rect.top;
                    let w = rect.right - rect.left;
                    let h = rect.bottom - rect.top;
                    if rel_x < edge || rel_x >= w - edge || rel_y < edge || rel_y >= h - edge {
                        let code = match (
                            rel_x < corner,
                            rel_x >= w - corner,
                            rel_y < corner,
                            rel_y >= h - corner,
                        ) {
                            (true, _, true, _) => HTTOPLEFT,
                            (_, true, true, _) => HTTOPRIGHT,
                            (true, _, _, true) => HTBOTTOMLEFT,
                            (_, true, _, true) => HTBOTTOMRIGHT,
                            (true, _, _, _) => HTLEFT,
                            (_, true, _, _) => HTRIGHT,
                            (_, _, true, _) => HTTOP,
                            _ => HTBOTTOM,
                        };
                        return LRESULT(code as isize);
                    }
                    return hit;
                }
                WM_STYLECHANGING if wparam.0 as i32 == GWL_EXSTYLE.0 => {
                    // Keep CPUI's layered surface when winit rewrites the extended style.
                    if let Some(style) = (lparam.0 as *mut STYLESTRUCT).as_mut() {
                        style.styleNew |= WS_EX_LAYERED.0;
                    }
                }
                WM_ERASEBKGND => return LRESULT(1),
                WM_NCDESTROY => {
                    let _ = RemoveWindowSubclass(hwnd, Some(floating_window_subclass), uid);
                }
                _ => {}
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
    }

    pub fn configure_floating_window(ui: &mut cpui::Ui<'_>, resizable: bool) {
        use windows::Win32::Graphics::Dwm::*;

        let Some(id) = handle(ui) else { return };
        if ui.local("floating-window-dwm", || 0isize) == id {
            return;
        }

        let hwnd = HWND(id as _);
        let policy = DWMNCRP_DISABLED;
        let corner = DWMWCP_DONOTROUND;
        let disable_transitions = windows::core::BOOL(1);
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY,
                (&raw const policy).cast(),
                size_of::<DWMNCRENDERINGPOLICY>() as u32,
            );
            // Windows 10 does not support the corner preference.
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner).cast(),
                size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                (&raw const disable_transitions).cast(),
                size_of::<windows::core::BOOL>() as u32,
            );
            let _ = SetWindowSubclass(
                hwnd,
                Some(floating_window_subclass),
                FLOATING_SUBCLASS,
                resizable as usize,
            );
        }
        ui.local_mut("floating-window-dwm", || 0isize, |v| *v = id);
    }

    static TOOLBAR_HWND: AtomicIsize = AtomicIsize::new(0);
    static STYLE: Mutex<Option<(isize, bool)>> = Mutex::new(None);
    fn handle(ui: &cpui::Ui<'_>) -> Option<isize> {
        let RawWindowHandle::Win32(h) = ui.window_handle().ok()?.as_raw() else {
            return None;
        };
        Some(h.hwnd.get())
    }
    pub fn clear() {
        TOOLBAR_HWND.store(0, Ordering::Release);
        *STYLE.lock() = None;
    }
    pub fn sync_toolbar_native(ui: &cpui::Ui<'_>, input_mode: bool) {
        let Some(id) = handle(ui) else { return };
        TOOLBAR_HWND.store(id, Ordering::Release);
        let previous = *STYLE.lock();
        if previous == Some((id, input_mode)) {
            return;
        }
        let hwnd = HWND(id as _);
        unsafe {
            let mut style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 | WS_EX_TOOLWINDOW.0;
            let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED;
            if input_mode {
                style &= !WS_EX_NOACTIVATE.0;
            } else {
                style |= WS_EX_NOACTIVATE.0;
                flags |= SWP_NOACTIVATE;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style as isize);
            if SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags).is_err() {
                return;
            }
            if input_mode && previous == Some((id, false)) {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        *STYLE.lock() = Some((id, input_mode));
    }
    pub fn point_inside_toolbar(x: f64, y: f64) -> bool {
        let id = TOOLBAR_HWND.load(Ordering::Acquire);
        let hwnd = HWND(id as _);
        let mut r = RECT::default();
        unsafe {
            id != 0
                && IsWindowVisible(hwnd).as_bool()
                && GetWindowRect(hwnd, &mut r).is_ok()
                && x >= r.left as f64 - 2.
                && x <= r.right as f64 + 2.
                && y >= r.top as f64 - 2.
                && y <= r.bottom as f64 + 2.
        }
    }
    pub fn current_cursor_position() -> Option<(f64, f64)> {
        let mut p = POINT::default();
        unsafe {
            GetPhysicalCursorPos(&mut p)
                .or_else(|_| GetCursorPos(&mut p))
                .ok()?;
        }
        Some((p.x.into(), p.y.into()))
    }
    fn rect(hwnd: HWND) -> Option<RECT> {
        let mut r = RECT::default();
        unsafe {
            GetWindowRect(hwnd, &mut r).ok()?;
        }
        (r.right > r.left && r.bottom > r.top).then_some(r)
    }
    pub fn window_center(ui: &cpui::Ui<'_>) -> Option<(f64, f64)> {
        let r = rect(HWND(handle(ui)? as _))?;
        Some((
            (r.left as f64 + r.right as f64) / 2.,
            (r.top as f64 + r.bottom as f64) / 2.,
        ))
    }
    fn work_area(anchor: Option<(f64, f64)>) -> Option<[f64; 4]> {
        let (point, flags) = match anchor {
            Some((x, y)) => (
                POINT {
                    x: x.round() as i32,
                    y: y.round() as i32,
                },
                MONITOR_DEFAULTTONEAREST,
            ),
            None => (POINT::default(), MONITOR_DEFAULTTOPRIMARY),
        };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            GetMonitorInfoW(MonitorFromPoint(point, flags), &mut info)
                .as_bool()
                .then_some(())?;
        }
        let a = info.rcWork;
        Some([a.left, a.top, a.right, a.bottom].map(f64::from))
    }

    fn move_window(
        ui: &cpui::Ui<'_>,
        anchor: Option<(f64, f64)>,
        toolbar: bool,
        place: impl Fn((f64, f64), [f64; 4], f64) -> (f64, f64),
    ) -> Option<()> {
        let hwnd = HWND(handle(ui)? as _);
        let mut r = rect(hwnd)?;
        let size = |r: RECT| ((r.right - r.left) as f64, (r.bottom - r.top) as f64);
        let key = |r| {
            anchor.map(|(x, y)| {
                let (w, h) = size(r);
                [x, y, w, h]
            })
        };
        if toolbar && *LAST_POSITION.lock() == key(r) {
            return Some(());
        }
        let area = work_area(anchor)?;
        let logical_height = ui.window_size().1.max(1.) as f64;
        let flags = SWP_NOSIZE | SWP_NOACTIVATE;
        let (after, flags) = if toolbar {
            (Some(HWND_TOPMOST), flags)
        } else {
            (None, flags | SWP_NOZORDER)
        };
        // Crossing monitors can synchronously resize the window via WM_DPICHANGED.
        for pass in 0..2 {
            let dimensions = size(r);
            let scale = (dimensions.1 / logical_height).clamp(1., 4.);
            let (x, y) = place(dimensions, area, scale);
            let (x, y) = (x.round() as i32, y.round() as i32);
            if pass == 1 && r.left.abs_diff(x) <= 1 && r.top.abs_diff(y) <= 1 {
                break;
            }
            unsafe {
                SetWindowPos(hwnd, after, x, y, 0, 0, flags).ok()?;
            }
            if pass == 0 {
                r = rect(hwnd)?;
            }
        }
        if toolbar {
            *LAST_POSITION.lock() = key(r);
        }
        Some(())
    }
    pub fn position_toolbar_at_cursor(ui: &mut cpui::Ui<'_>, x: f64, y: f64) {
        move_window(ui, Some((x, y)), true, |size, area, scale| {
            toolbar_placement(x, y, size, area, scale)
        });
    }
    pub fn position_window_at(ui: &mut cpui::Ui<'_>, placement: WindowPlacement) -> bool {
        move_window(ui, placement.anchor(), false, |size, area, scale| {
            window_placement(placement, size, area, scale)
        })
        .is_some()
    }
}

pub use auto_start::{is_auto_start_enabled, set_auto_start_enabled};

#[cfg(windows)]
mod auto_start {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::{Foundation::ERROR_FILE_NOT_FOUND, System::Registry::*},
        core::{PCWSTR, w},
    };

    const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    const NAME: PCWSTR = w!("Popper");

    pub fn is_auto_start_enabled() -> bool {
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                RRF_RT_REG_SZ,
                None,
                None,
                None,
            )
            .is_ok()
        }
    }

    pub fn set_auto_start_enabled(enabled: bool) -> Result<(), String> {
        let mut key = HKEY::default();
        let result = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let quote = b'"' as u16;
            let command: Vec<u8> = std::iter::once(quote)
                .chain(exe.as_os_str().encode_wide())
                .chain([quote, 0])
                .flat_map(u16::to_le_bytes)
                .collect();
            unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    RUN,
                    None,
                    PCWSTR::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    None,
                    &mut key,
                    None,
                )
                .ok()
                .map_err(|e| e.to_string())?;
                RegSetValueExW(key, NAME, None, REG_SZ, Some(&command))
            }
        } else {
            let open =
                unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN, None, KEY_SET_VALUE, &mut key) };
            if open == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            open.ok().map_err(|e| e.to_string())?;
            unsafe { RegDeleteValueW(key, NAME) }
        };
        unsafe {
            let _ = RegCloseKey(key);
        }
        if !enabled && result == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        result.ok().map_err(|e| e.to_string())
    }
}

#[cfg(unix)]
mod auto_start {
    use crate::desktop::ID;
    use std::{env, fs, io::ErrorKind, path::PathBuf};

    fn entry_path() -> Option<PathBuf> {
        let home = || {
            env::var_os("HOME")
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        };
        #[cfg(target_os = "macos")]
        let path = home()?
            .join("Library/LaunchAgents")
            .join(format!("{ID}.plist"));
        #[cfg(not(target_os = "macos"))]
        let path = env::var_os("XDG_CONFIG_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| home().map(|p| p.join(".config")))?
            .join("autostart")
            .join(format!("{ID}.desktop"));
        Some(path)
    }

    pub fn is_auto_start_enabled() -> bool {
        entry_path().is_some_and(|path| path.is_file())
    }

    pub fn set_auto_start_enabled(enabled: bool) -> Result<(), String> {
        let path = entry_path().ok_or("无法确定自启动配置目录")?;
        if !enabled {
            return match fs::remove_file(path) {
                Err(e) if e.kind() != ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            };
        }
        let exe = env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.to_str().ok_or("程序路径不是有效的 UTF-8")?;
        fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| fs::write(path, entry(exe)))
            .map_err(|e| e.to_string())
    }

    #[cfg(target_os = "macos")]
    fn entry(exe: &str) -> String {
        let exe = exe
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>{ID}</string>
    <key>ProgramArguments</key><array><string>{exe}</string></array>
    <key>RunAtLoad</key><true/>
</dict>
</plist>
"#
        )
    }

    #[cfg(not(target_os = "macos"))]
    fn entry(exe: &str) -> String {
        // Desktop entries decode string escapes before parsing Exec arguments.
        let exe = exe
            .replace('\\', r"\\")
            .replace('"', r#"\""#)
            .replace('$', r"\$")
            .replace('`', r"\`")
            .replace('\\', r"\\")
            .replace('%', "%%")
            .replace('\n', r"\n")
            .replace('\r', r"\r");
        format!(
            r#"[Desktop Entry]
Type=Application
Name=Popper
Exec="{exe}"
X-GNOME-Autostart-enabled=true
"#
        )
    }
}

pub fn replace_selection_with_text(
    text: &str,
    sink: crate::bridge::CpuiActionSink,
) -> Result<(), String> {
    copy_to_clipboard(None, text)?;
    std::thread::Builder::new()
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            if !paste_selection() {
                sink.send(crate::bridge::UiEvent::OutputError(
                    "无法模拟粘贴，结果已复制".into(),
                ));
            }
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(windows)]
fn paste_selection() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |vk, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs = [
        key(VK_CONTROL, Default::default()),
        key(VK_V, Default::default()),
        key(VK_V, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) == inputs.len() as u32 }
}

#[cfg(target_os = "macos")]
fn paste_selection() -> bool {
    Command::new("osascript")
        .args([
            "-e",
            r#"tell application "System Events" to keystroke "v" using command down"#,
        ])
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn paste_selection() -> bool {
    Command::new("xdotool")
        .args(["key", "--clearmodifiers", "ctrl+v"])
        .status()
        .is_ok_and(|s| s.success())
        || Command::new("wtype")
            .args(["-M", "ctrl", "-P", "v", "-p", "v", "-m", "ctrl"])
            .status()
            .is_ok_and(|s| s.success())
}

pub fn capture_window_options(
    bounds: popper_core::capture::CaptureRect,
    scale: f64,
) -> cpui::Options {
    let scale = scale as f32;
    base("屏幕截图")
        .always_on_top(true)
        .decorations(false)
        .resizable(false)
        .position(bounds.x as f32 / scale, bounds.y as f32 / scale)
        .size(bounds.width as f32 / scale, bounds.height as f32 / scale)
}

pub fn pin_window_options(bounds: popper_core::capture::CaptureRect, top: bool) -> cpui::Options {
    base("浮动贴图")
        .always_on_top(top)
        .position(bounds.x as f32, bounds.y as f32)
        .size(
            bounds.width.clamp(320, 900) as f32,
            bounds.height.clamp(160, 640) as f32 + 52.,
        )
}
