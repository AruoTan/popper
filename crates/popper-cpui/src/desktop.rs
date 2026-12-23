#[cfg(not(windows))]
use cpui::Shortcut;
use cpui::{Bitmap, Waker};
use cpui_desktop::{Acquired, SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu};
#[cfg(not(windows))]
use cpui_desktop::{Event, GlobalShortcuts};
pub const ID: &str = "com.local.popper";
const TRAY_ICON_64: &[u8] = include_bytes!("../../../assets/tray/png/popper-tray-64x64.png");

#[cfg(windows)]
fn windows_taskbar_is_light() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;

    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // The DWORD buffer and its byte count remain valid throughout the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    status.is_ok() && value == 1
}

#[cfg(windows)]
fn tray_icon_bitmap(light_taskbar: bool) -> Option<Bitmap> {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

    let png: &[u8] = match unsafe { GetSystemMetrics(SM_CXSMICON) } {
        ..=16 => include_bytes!("../../../assets/tray/png/popper-tray-16x16.png"),
        ..=24 => include_bytes!("../../../assets/tray/png/popper-tray-24x24.png"),
        ..=32 => include_bytes!("../../../assets/tray/png/popper-tray-32x32.png"),
        ..=48 => include_bytes!("../../../assets/tray/png/popper-tray-48x48.png"),
        _ => TRAY_ICON_64,
    };
    let bitmap = optional(Bitmap::from_png(png))?;
    if light_taskbar {
        return Some(bitmap);
    }
    let (width, height) = bitmap.size();
    let mut rgba = bitmap.rgba().to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        if pixel[3] != 0 {
            pixel[..3].fill(255);
        }
    }
    Bitmap::from_rgba(width, height, rgba)
}

#[derive(Clone, Copy)]
pub enum DesktopEvent {
    Settings,
    Ask,
    Demo,
    Capture,
    DemoCapture,
    PastePin,
    TogglePins,
    RestorePin,
    #[cfg_attr(windows, allow(dead_code))] // Only CPUI reports asynchronous rejection.
    CaptureRejected,
    #[cfg_attr(windows, allow(dead_code))] // Only CPUI reports asynchronous rejection.
    PasteRejected,
    Grant,
    Quit,
    #[cfg_attr(windows, allow(dead_code))] // Only CPUI reports asynchronous rejection.
    Rejected,
}
pub fn flags(args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>) -> Vec<DesktopEvent> {
    args.into_iter()
        .filter_map(|a| match a.as_ref().to_str()? {
            "--settings" => Some(DesktopEvent::Settings),
            "--quick-ask" => Some(DesktopEvent::Ask),
            "--demo-capture" => Some(DesktopEvent::DemoCapture),
            "--toggle-pins" => Some(DesktopEvent::TogglePins),
            "--demo-toolbar" => Some(DesktopEvent::Demo),
            _ => None,
        })
        .collect()
}
#[cfg(not(windows))]
pub fn parse_popper_shortcut(value: &str) -> Option<Shortcut> {
    if !popper_core::quick_ask::valid_shortcut(value) {
        return None;
    }
    let mut parts = value.split('+');
    let key = parts.next_back()?;
    let mut s = match key {
        "Backquote" => Shortcut::new('`'),
        "Backslash" => Shortcut::new('\\'),
        "BracketLeft" => Shortcut::new('['),
        "BracketRight" => Shortcut::new(']'),
        "Comma" => Shortcut::new(','),
        "Equal" => Shortcut::new('='),
        "Minus" => Shortcut::new('-'),
        "Period" => Shortcut::new('.'),
        "Quote" => Shortcut::new('\''),
        "Semicolon" => Shortcut::new(';'),
        "Slash" => Shortcut::new('/'),
        _ => Shortcut::parse(
            key.strip_prefix("Key")
                .or_else(|| key.strip_prefix("Digit"))
                .or_else(|| key.strip_prefix("Arrow"))
                .unwrap_or(key),
        )?,
    };
    for m in parts {
        match m {
            "Control" => s.mods.ctrl = true,
            "Super" => s.mods.cmd = true,
            "Alt" => s.mods.alt = true,
            "Shift" => s.mods.shift = true,
            _ => return None,
        }
    }
    Some(s)
}
pub struct DesktopIntegration {
    instance: Option<SingleInstance>,
    tray: Option<Tray>,
    pin_menu: (Option<bool>, bool),
    #[cfg(windows)]
    tray_light_theme: Option<bool>,
    #[cfg(windows)]
    tray_theme_checked: Option<std::time::Instant>,
    #[cfg(not(windows))]
    keys: Option<GlobalShortcuts>,
    #[cfg(not(windows))]
    registered: [Option<Shortcut>; 3],
    #[cfg(windows)]
    keys: Option<native::Bindings>,
    bound: bool,
}
fn optional<T, E: std::fmt::Display>(r: Result<T, E>) -> Option<T> {
    r.map_err(|e| eprintln!("Popper desktop: {e}")).ok()
}
impl DesktopIntegration {
    pub fn new(skip: bool) -> Option<Self> {
        let instance = if skip {
            None
        } else {
            match optional(SingleInstance::acquire(ID)) {
                Some(Acquired::Forwarded) => return None,
                Some(Acquired::Held(i)) => Some(i),
                None => None,
            }
        };
        Some(Self {
            instance,
            tray: None,
            pin_menu: (None, false),
            #[cfg(windows)]
            tray_light_theme: None,
            #[cfg(windows)]
            tray_theme_checked: None,
            #[cfg(not(windows))]
            keys: optional(GlobalShortcuts::new(ID)),
            #[cfg(not(windows))]
            registered: [None; 3],
            #[cfg(windows)]
            keys: None,
            bound: false,
        })
    }
    pub fn sync_pin_menu(&mut self, visible: Option<bool>, restore: bool, authorized: bool) {
        if self.pin_menu != (visible, restore) {
            self.pin_menu = (visible, restore);
            if self.tray.is_some() {
                self.set_tray_enabled(true, authorized, None)
            }
        }
    }
    pub fn set_tray_enabled(
        &mut self,
        enabled: bool,
        authorized: bool,
        waker: Option<cpui::Waker>,
    ) {
        if !enabled {
            self.tray = None;
            #[cfg(windows)]
            {
                self.tray_light_theme = None;
                self.tray_theme_checked = None;
            }
            return;
        }
        if self.tray.is_none() {
            #[cfg(not(windows))]
            let bitmap = optional(Bitmap::from_png(TRAY_ICON_64));
            #[cfg(windows)]
            let light = windows_taskbar_is_light();
            #[cfg(windows)]
            let bitmap = tray_icon_bitmap(light);
            self.tray = bitmap.and_then(|b| optional(Tray::new(ID, &b)));
            #[cfg(windows)]
            if self.tray.is_some() {
                self.tray_light_theme = Some(light);
                self.tray_theme_checked = Some(std::time::Instant::now());
            }
            if let (Some(t), Some(w)) = (&self.tray, waker) {
                t.wake_with(w)
            }
        }
        if let Some(t) = &self.tray {
            let mut menu = TrayMenu::new();
            if cfg!(target_os = "macos") && !authorized {
                menu = menu.item(TrayItem::new("grant", "授予辅助功能权限"));
            }
            t.set_tooltip("Popper");
            menu = menu
                .item(TrayItem::new("ask", "快捷提问"))
                .item(TrayItem::new("capture", "屏幕截图"));
            if let Some(visible) = self.pin_menu.0 {
                menu = menu.item(TrayItem::new(
                    "toggle-pins",
                    if visible {
                        "隐藏全部贴图"
                    } else {
                        "显示全部贴图"
                    },
                ));
            }
            if self.pin_menu.1 {
                menu = menu.item(TrayItem::new("restore-pin", "恢复最近关闭的贴图"));
            }
            t.set_menu(
                &menu
                    .item(TrayItem::new("settings", "设置"))
                    .separator()
                    .item(TrayItem::new("quit", "退出 Popper")),
            );
        }
    }
    #[cfg(windows)]
    pub fn sync_shortcuts(
        &mut self,
        settings: &popper_core::models::PublicSettings,
    ) -> [Option<String>; 3] {
        self.keys = None;
        let values = [
            &settings.quick_ask_shortcut,
            &settings.capture.shortcut,
            &settings.capture.paste_shortcut,
        ];
        match native::Bindings::new(values) {
            Ok((keys, errors)) => {
                self.keys = Some(keys);
                errors
            }
            Err(e) => values.map(|v| (!v.is_empty()).then(|| format!("全局快捷键不可用（{e}）"))),
        }
    }
    #[cfg(not(windows))]
    pub fn sync_shortcuts(
        &mut self,
        settings: &popper_core::models::PublicSettings,
    ) -> [Option<String>; 3] {
        // Release all slots first so two actions can exchange bindings.
        if let Some(keys) = &self.keys {
            for old in self.registered.iter_mut().filter_map(Option::take) {
                keys.unregister(old);
            }
        }
        let bindings = [
            (&settings.quick_ask_shortcut, "快捷提问"),
            (&settings.capture.shortcut, "屏幕截图"),
            (&settings.capture.paste_shortcut, "贴图"),
        ];
        std::array::from_fn(|i| {
            let (value, title) = bindings[i];
            if value.is_empty() {
                return None;
            }
            let Some(s) = parse_popper_shortcut(value) else {
                return Some(format!("不支持快捷键 {value}"));
            };
            if self.registered.contains(&Some(s)) {
                return Some(format!("快捷键 {value} 已被其他操作使用"));
            }
            let Some(keys) = &self.keys else {
                return Some("全局快捷键不可用".into());
            };
            if let Err(e) = keys.register(s, title) {
                return Some(e.to_string());
            }
            self.registered[i] = Some(s);
            None
        })
    }
    pub fn update(&mut self, w: Waker) -> Vec<DesktopEvent> {
        let mut out = vec![];
        if let Some(i) = &self.instance {
            if !self.bound {
                i.wake_with(w.clone())
            }
            for a in i.activations() {
                let mut f = flags(a.args());
                if f.is_empty() {
                    f.push(DesktopEvent::Settings)
                }
                out.extend(f)
            }
        }
        if let Some(t) = &self.tray {
            if !self.bound {
                t.wake_with(w.clone())
            }
            #[cfg(windows)]
            if self
                .tray_theme_checked
                .is_none_or(|last| last.elapsed() >= std::time::Duration::from_secs(2))
            {
                self.tray_theme_checked = Some(std::time::Instant::now());
                let light = windows_taskbar_is_light();
                if self.tray_light_theme != Some(light)
                    && let Some(bitmap) = tray_icon_bitmap(light)
                {
                    t.set_icon(&bitmap);
                    self.tray_light_theme = Some(light);
                }
            }
            for e in t.events() {
                out.push(match e {
                    TrayEvent::Clicked => DesktopEvent::Ask,
                    TrayEvent::Menu(id) => match id.as_str() {
                        "grant" => DesktopEvent::Grant,
                        "capture" => DesktopEvent::Capture,
                        "toggle-pins" => DesktopEvent::TogglePins,
                        "restore-pin" => DesktopEvent::RestorePin,
                        "settings" => DesktopEvent::Settings,
                        "quit" => DesktopEvent::Quit,
                        "ask" => DesktopEvent::Ask,
                        _ => continue,
                    },
                    _ => continue,
                })
            }
        }
        let pressed = [
            DesktopEvent::Ask,
            DesktopEvent::Capture,
            DesktopEvent::PastePin,
        ];
        #[cfg(windows)]
        if let Some(keys) = &self.keys {
            keys.waker.get_or_init(|| w.clone());
            out.extend(keys.presses.try_iter().map(|slot| pressed[slot]));
        }
        #[cfg(not(windows))]
        if let Some(k) = &self.keys {
            if !self.bound {
                k.wake_with(w)
            }
            let rejected = [
                DesktopEvent::Rejected,
                DesktopEvent::CaptureRejected,
                DesktopEvent::PasteRejected,
            ];
            for e in k.events() {
                let (shortcut, events) = match e {
                    Event::Pressed(s) => (s, &pressed),
                    Event::Rejected(s) => (s, &rejected),
                    _ => continue,
                };
                if let Some(slot) = self.registered.iter().position(|s| *s == Some(shortcut)) {
                    out.push(events[slot]);
                }
            }
        }
        self.bound = true;
        out
    }
}

#[cfg(windows)]
mod native {
    use super::Waker;
    use std::sync::{Arc, OnceLock, mpsc};
    use windows::Win32::{
        Foundation::ERROR_HOTKEY_ALREADY_REGISTERED,
        System::Threading::GetCurrentThreadId,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    };

    fn parse(value: &str) -> Option<(HOT_KEY_MODIFIERS, VIRTUAL_KEY)> {
        let mut parts = value.split('+');
        let key = parts.next_back()?;
        // Also accept the compact letter form (e.g. Super+Shift+A).
        let compact = key.len() == 1 && key.as_bytes()[0].is_ascii_uppercase();
        if !popper_core::quick_ask::valid_shortcut(value)
            && !(compact
                && popper_core::quick_ask::valid_shortcut(&format!(
                    "{}Key{key}",
                    &value[..value.len() - 1]
                )))
        {
            return None;
        }
        let mut mods = MOD_NOREPEAT;
        for part in parts {
            mods |= match part {
                "Alt" => MOD_ALT,
                "Shift" => MOD_SHIFT,
                "Control" => MOD_CONTROL,
                "Super" => MOD_WIN,
                _ => return None,
            };
        }
        let vk = match key {
            "PrintScreen" => VK_SNAPSHOT,
            "Pause" => VK_PAUSE,
            "ScrollLock" => VK_SCROLL,
            "Insert" => VK_INSERT,
            "Delete" => VK_DELETE,
            "Home" => VK_HOME,
            "End" => VK_END,
            "PageUp" => VK_PRIOR,
            "PageDown" => VK_NEXT,
            "ArrowLeft" => VK_LEFT,
            "ArrowUp" => VK_UP,
            "ArrowRight" => VK_RIGHT,
            "ArrowDown" => VK_DOWN,
            "Space" => VK_SPACE,
            "Tab" => VK_TAB,
            "Enter" => VK_RETURN,
            "NumpadEnter" => VK_RETURN,
            "Backspace" => VK_BACK,
            "Escape" => VK_ESCAPE,
            "CapsLock" => VK_CAPITAL,
            "NumLock" => VK_NUMLOCK,
            "NumpadAdd" => VK_ADD,
            "NumpadSubtract" => VK_SUBTRACT,
            "NumpadMultiply" => VK_MULTIPLY,
            "NumpadDivide" => VK_DIVIDE,
            "NumpadDecimal" => VK_DECIMAL,
            "NumpadEqual" => VK_OEM_NEC_EQUAL,
            "Backquote" => VK_OEM_3,
            "Minus" => VK_OEM_MINUS,
            "Equal" => VK_OEM_PLUS,
            "BracketLeft" => VK_OEM_4,
            "BracketRight" => VK_OEM_6,
            "Backslash" => VK_OEM_5,
            "Semicolon" => VK_OEM_1,
            "Quote" => VK_OEM_7,
            "Comma" => VK_OEM_COMMA,
            "Period" => VK_OEM_PERIOD,
            "Slash" => VK_OEM_2,
            _ if compact || key.starts_with("Key") || key.starts_with("Digit") => {
                VIRTUAL_KEY((*key.as_bytes().last()?).into())
            }
            _ if key.starts_with("Numpad") => {
                VIRTUAL_KEY(VK_NUMPAD0.0 + key[6..].parse::<u16>().ok()?)
            }
            _ => VIRTUAL_KEY(VK_F1.0 + key.strip_prefix('F')?.parse::<u16>().ok()? - 1),
        };
        Some((mods, vk))
    }

    type Errors = [Option<String>; 3];
    pub(super) struct Bindings {
        thread_id: u32,
        thread: Option<std::thread::JoinHandle<()>>,
        pub(super) presses: mpsc::Receiver<usize>,
        pub(super) waker: Arc<OnceLock<Waker>>,
    }
    impl Bindings {
        pub(super) fn new(values: [&String; 3]) -> Result<(Self, Errors), String> {
            let mut errors: Errors = Default::default();
            let mut keys = [None; 3];
            for (i, value) in values.into_iter().enumerate() {
                if value.is_empty() {
                    continue;
                }
                match parse(value) {
                    None => errors[i] = Some(format!("不支持快捷键 {value}")),
                    Some(k) if keys.contains(&Some(k)) => {
                        errors[i] = Some(format!("快捷键 {value} 已被其他操作使用"))
                    }
                    Some(k) => keys[i] = Some(k),
                }
            }
            let (ready, result) = mpsc::channel();
            let (send, presses) = mpsc::channel();
            let waker = Arc::new(OnceLock::<Waker>::new());
            let wake = waker.clone();
            // Register and release the whole batch on the owning thread. WM_QUIT
            // completes the batch before a settings change can reuse any binding.
            let thread = std::thread::Builder::new()
                .name("global-shortcuts".into())
                .spawn(move || unsafe {
                    let mut msg = MSG::default();
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    for (i, key) in keys.iter_mut().enumerate() {
                        if let Some((mods, vk)) = *key
                            && let Err(e) = RegisterHotKey(None, i as i32 + 1, mods, vk.0.into())
                        {
                            *key = None;
                            errors[i] = Some(
                                if e.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
                                    "快捷键已被其他程序占用".into()
                                } else {
                                    format!("快捷键注册失败（{e}）")
                                },
                            );
                        }
                    }
                    if ready.send((GetCurrentThreadId(), errors)).is_ok() {
                        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                            if msg.message == WM_HOTKEY && (1..=keys.len()).contains(&msg.wParam.0)
                            {
                                if send.send(msg.wParam.0 - 1).is_err() {
                                    break;
                                }
                                if let Some(w) = wake.get() {
                                    w.wake();
                                }
                            }
                        }
                    }
                    for (i, key) in keys.iter().enumerate() {
                        if key.is_some() {
                            let _ = UnregisterHotKey(None, i as i32 + 1);
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            let (thread_id, errors) = result.recv().map_err(|e| e.to_string())?;
            Ok((
                Self {
                    thread_id,
                    thread: Some(thread),
                    presses,
                    waker,
                },
                errors,
            ))
        }
    }
    impl Drop for Bindings {
        fn drop(&mut self) {
            use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
            // Wait for unregister before binding the same key again.
            if unsafe {
                PostThreadMessageW(
                    self.thread_id,
                    WM_QUIT,
                    Default::default(),
                    Default::default(),
                )
            }
            .is_ok()
                && let Some(thread) = self.thread.take()
            {
                let _ = thread.join();
            }
        }
    }
}
