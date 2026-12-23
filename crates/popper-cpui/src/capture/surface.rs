use cpui::Ui;
use image::RgbaImage;
use popper_core::capture::CaptureRect;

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
    pub fn configure_overlay(ui: &Ui<'_>) {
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
    pub fn copy_rgba_to_clipboard(rgba: &RgbaImage) -> Result<(), String> {
        let owner = unsafe { GetActiveWindow() };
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
    pub fn hwnd_from_ui(_: &Ui<'_>) -> Option<isize> {
        None
    }
    pub fn configure_overlay(_: &Ui<'_>) {}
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
    pub fn copy_rgba_to_clipboard(_: &RgbaImage) -> Result<(), String> {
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
