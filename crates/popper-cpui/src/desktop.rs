use cpui::{Bitmap, Shortcut, Waker};
use cpui_desktop::{
    Acquired, Event, GlobalShortcuts, SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu,
};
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

pub enum DesktopEvent {
    Settings,
    Ask,
    Demo,
    Grant,
    Quit,
    Rejected,
}
pub fn flags(args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>) -> Vec<DesktopEvent> {
    args.into_iter()
        .filter_map(|a| match a.as_ref().to_str()? {
            "--settings" => Some(DesktopEvent::Settings),
            "--quick-ask" => Some(DesktopEvent::Ask),
            "--demo-toolbar" => Some(DesktopEvent::Demo),
            _ => None,
        })
        .collect()
}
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
    #[cfg(windows)]
    tray_light_theme: Option<bool>,
    #[cfg(windows)]
    tray_theme_checked: Option<std::time::Instant>,
    keys: Option<GlobalShortcuts>,
    registered: Option<Shortcut>,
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
            #[cfg(windows)]
            tray_light_theme: None,
            #[cfg(windows)]
            tray_theme_checked: None,
            keys: optional(GlobalShortcuts::new(ID)),
            registered: None,
            bound: false,
        })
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
            t.set_menu(
                &menu
                    .item(TrayItem::new("ask", "快捷提问"))
                    .item(TrayItem::new("settings", "设置"))
                    .separator()
                    .item(TrayItem::new("quit", "退出 Popper")),
            );
        }
    }
    pub fn sync_quick_ask_shortcut(&mut self, shortcut: Option<&str>) -> Option<String> {
        if let (Some(k), Some(old)) = (&self.keys, self.registered.take()) {
            k.unregister(old)
        }
        let value = shortcut.filter(|s| !s.is_empty())?;
        let Some(s) = parse_popper_shortcut(value) else {
            return Some(format!("不支持快捷键 {value}"));
        };
        let Some(k) = &self.keys else {
            return Some("全局快捷键不可用".into());
        };
        if let Err(e) = k.register(s, "快捷提问") {
            return Some(e.to_string());
        }
        self.registered = Some(s);
        None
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
                        "settings" => DesktopEvent::Settings,
                        "quit" => DesktopEvent::Quit,
                        "ask" => DesktopEvent::Ask,
                        _ => continue,
                    },
                    _ => continue,
                })
            }
        }
        if let Some(k) = &self.keys {
            if !self.bound {
                k.wake_with(w)
            }
            for e in k.events() {
                match e {
                    Event::Pressed(s) if Some(s) == self.registered => out.push(DesktopEvent::Ask),
                    Event::Rejected(s) if Some(s) == self.registered => {
                        out.push(DesktopEvent::Rejected)
                    }
                    _ => {}
                }
            }
        }
        self.bound = true;
        out
    }
}
