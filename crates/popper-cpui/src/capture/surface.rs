use cpui::Ui;
use image::RgbaImage;
use popper_core::capture::{CapturePoint, CaptureRect};

#[cfg(windows)]
mod native {
    use super::*;
    use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use popper_core::capture::{clipboard, platform};
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Gdi::{
            CombineRgn, CreateRectRgn, DeleteObject, HGDIOBJ, HRGN, RGN_DIFF, RGN_OR, SetWindowRgn,
        },
        UI::Input::KeyboardAndMouse::GetActiveWindow,
    };

    pub fn secondary_button_down() -> bool {
        use windows::Win32::UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
            WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON},
        };
        let vk = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } == 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
    }

    pub fn hwnd_from_ui(ui: &Ui<'_>) -> Option<isize> {
        let RawWindowHandle::Win32(h) = ui.window_handle().ok()?.as_raw() else {
            return None;
        };
        Some(h.hwnd.get())
    }
    fn window(ui: &Ui<'_>) -> Result<HWND, String> {
        hwnd_from_ui(ui)
            .map(|h| HWND(h as *mut _))
            .ok_or_else(|| "截图窗口句柄不可用".into())
    }
    pub fn move_overlay_to_screen(ui: &Ui<'_>, screen: CaptureRect) -> Result<(), String> {
        use windows::Win32::UI::WindowsAndMessaging::{
            HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos,
        };
        let hwnd = window(ui)?;
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                screen.x,
                screen.y,
                screen.width as i32,
                screen.height as i32,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
        .map_err(|e| format!("移动录屏窗口失败：{e}"))
    }

    pub fn ensure_overlay_bounds(ui: &Ui<'_>, screen: CaptureRect) {
        use windows::Win32::{
            Foundation::RECT,
            UI::WindowsAndMessaging::{
                GetWindowRect, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SetWindowPos,
            },
        };
        let Ok(hwnd) = window(ui) else { return };
        let width = screen.width as i32;
        let height = screen.height as i32;
        let target = RECT {
            left: screen.x,
            top: screen.y,
            right: screen.x + width,
            bottom: screen.y + height,
        };
        // Crossing monitors can synchronously resize the window via WM_DPICHANGED.
        for _ in 0..2 {
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() && rect == target {
                return;
            }
            if let Err(error) = unsafe {
                SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    screen.x,
                    screen.y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED,
                )
            } {
                eprintln!("调整截图窗口失败：{error}");
                return;
            }
        }
    }

    pub fn configure_overlay(ui: &Ui<'_>, screen: CaptureRect) {
        ensure_overlay_bounds(ui, screen);
        present_overlay(ui);
        ensure_overlay_bounds(ui, screen);
    }

    pub fn present_overlay(ui: &Ui<'_>) {
        if let Ok(hwnd) = window(ui) {
            // initial=true also calls configure_capture_surface before showing the overlay.
            if let Err(error) = platform::present_capture(hwnd, true) {
                eprintln!("截图窗口初始化失败：{error}");
            }
        }
    }
    pub fn set_exclude_from_capture(ui: &Ui<'_>, exclude: bool) -> Result<(), String> {
        platform::exclude_from_capture(window(ui)?, exclude)
    }

    struct Region(HRGN);
    impl Drop for Region {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
    impl Region {
        fn new(rect: CaptureRect) -> Result<Self, String> {
            let right = rect
                .x
                .checked_add_unsigned(rect.width)
                .ok_or("区域横坐标越界")?;
            let bottom = rect
                .y
                .checked_add_unsigned(rect.height)
                .ok_or("区域纵坐标越界")?;
            let handle = unsafe { CreateRectRgn(rect.x, rect.y, right, bottom) };
            if handle.0.is_null() {
                return Err("无法创建截图区域".into());
            }
            Ok(Self(handle))
        }
        fn combine(&self, rect: CaptureRect, keep: bool) -> Result<(), String> {
            let other = Self::new(rect)?;
            let mode = if keep { RGN_OR } else { RGN_DIFF };
            if unsafe { CombineRgn(Some(self.0), Some(self.0), Some(other.0), mode) }.0 == 0 {
                return Err("无法合并截图区域".into());
            }
            Ok(())
        }
    }

    // As in core's ScrollLayout, hole and controls are window-local physical pixels.
    pub fn apply_passthrough_hole(
        ui: &Ui<'_>,
        outer: CaptureRect,
        hole: Option<CaptureRect>,
        keep_rects: &[CaptureRect],
    ) -> Result<(), String> {
        let hwnd = window(ui)?;
        platform::prepare_scroll_frame(hwnd)?;
        let Some(hole) = hole else { return clear(hwnd) };
        let bounds = CaptureRect {
            x: 0,
            y: 0,
            ..outer
        };
        let region = Region::new(bounds)?;
        region.combine(hole, false)?;
        for rect in keep_rects {
            if let Some(clipped) = bounds.intersect(*rect) {
                region.combine(clipped, true)?;
            }
        }
        if unsafe { SetWindowRgn(hwnd, Some(region.0), true) } == 0 {
            return Err("无法应用截图透传区域".into());
        }
        // On success Windows owns this HRGN.
        std::mem::forget(region);
        Ok(())
    }
    fn clear(hwnd: HWND) -> Result<(), String> {
        if unsafe { SetWindowRgn(hwnd, None, true) } == 0 {
            return Err("无法清除截图透传区域".into());
        }
        Ok(())
    }
    pub fn clear_passthrough_hole(ui: &Ui<'_>) {
        if let Err(error) = window(ui).and_then(clear) {
            eprintln!("{error}");
        }
    }
    pub fn drag_pin(
        ui: &Ui<'_>,
        anchor: Option<CapturePoint>,
    ) -> Result<Option<(CapturePoint, CaptureRect)>, String> {
        use windows::Win32::{Foundation::RECT, UI::WindowsAndMessaging::GetWindowRect};
        let hwnd = window(ui)?;
        let Some(anchor) = platform::drag_pin(hwnd, anchor)? else {
            return Ok(None);
        };
        let mut rect = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut rect) }.map_err(|e| e.to_string())?;
        let bounds = CaptureRect {
            x: rect.left,
            y: rect.top,
            width: (rect.right - rect.left).max(1) as u32,
            height: (rect.bottom - rect.top).max(1) as u32,
        };
        Ok(Some((anchor, bounds)))
    }
    pub fn configure_pin_surface(ui: &Ui<'_>) {
        if let Ok(hwnd) = window(ui) {
            platform::configure_capture_surface(hwnd);
        }
    }
    #[allow(dead_code)]
    pub fn is_foreground(ui: &Ui<'_>) -> bool {
        window(ui).and_then(platform::is_foreground).unwrap_or(true)
    }
    pub fn copy_rgba_to_clipboard_for(ui: &Ui<'_>, rgba: &RgbaImage) -> Result<(), String> {
        let owner = window(ui).unwrap_or_else(|_| unsafe { GetActiveWindow() });
        if owner.0.is_null() {
            return Err("未找到可用于复制图片的活动窗口".into());
        }
        clipboard::write(owner, rgba, &clipboard::png(rgba)?)
    }
    pub fn read_rgba_from_clipboard() -> Result<Option<RgbaImage>, String> {
        match clipboard::read() {
            Ok(image) => Ok(Some(image)),
            Err(message) if message == "剪贴板中没有可用的图片" => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[cfg(not(windows))]
mod native {
    use super::*;
    pub fn secondary_button_down() -> bool {
        false
    }
    pub fn hwnd_from_ui(_: &Ui<'_>) -> Option<isize> {
        None
    }
    #[allow(dead_code)]
    pub fn move_overlay_to_screen(_: &Ui<'_>, _: CaptureRect) -> Result<(), String> {
        Ok(())
    }
    pub fn ensure_overlay_bounds(_: &Ui<'_>, _: CaptureRect) {}
    pub fn configure_overlay(_: &Ui<'_>, _: CaptureRect) {}
    pub fn present_overlay(_: &Ui<'_>) {}
    pub fn set_exclude_from_capture(_: &Ui<'_>, _: bool) -> Result<(), String> {
        Ok(())
    }
    pub fn apply_passthrough_hole(
        _: &Ui<'_>,
        _: CaptureRect,
        _: Option<CaptureRect>,
        _: &[CaptureRect],
    ) -> Result<(), String> {
        Ok(())
    }
    pub fn clear_passthrough_hole(_: &Ui<'_>) {}
    pub fn drag_pin(
        _: &Ui<'_>,
        _: Option<CapturePoint>,
    ) -> Result<Option<(CapturePoint, CaptureRect)>, String> {
        Ok(None)
    }
    pub fn configure_pin_surface(_: &Ui<'_>) {}
    #[allow(dead_code)]
    pub fn is_foreground(_: &Ui<'_>) -> bool {
        true
    }
    pub fn copy_rgba_to_clipboard_for(_: &Ui<'_>, _: &RgbaImage) -> Result<(), String> {
        Err("仅 Windows 支持复制截图到剪贴板".into())
    }
    pub fn read_rgba_from_clipboard() -> Result<Option<RgbaImage>, String> {
        Err("仅 Windows 支持从剪贴板粘贴图片".into())
    }
}
pub use native::*;

// Subtract the entire client area before adding back only the interactive strips.
pub fn apply_keep_regions(
    ui: &Ui<'_>,
    outer: CaptureRect,
    keep_rects: &[CaptureRect],
) -> Result<(), String> {
    apply_passthrough_hole(
        ui,
        outer,
        Some(CaptureRect {
            x: 0,
            y: 0,
            ..outer
        }),
        keep_rects,
    )
}
