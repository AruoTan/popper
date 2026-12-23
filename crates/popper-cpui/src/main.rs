#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod app;
mod attachments;
mod bridge;
pub mod capture;
mod desktop;
mod markdown;
pub mod platform;
mod preview;
mod theme;
mod ui;
use popper_core::{actions::ActionService, app_paths, settings::SettingsRepository};
use std::sync::{Arc, mpsc};
fn main() -> Result<(), String> {
    #[cfg(windows)]
    {
        if popper_core::capture::run_animation_recovery_if_requested()
            || popper_core::capture::run_helper_if_requested()
            || popper_core::selection::run_windows_selection_helper_if_requested()
        {
            return Ok(());
        }
        app_paths::get()?;
        popper_core::capture::recover_animation_settings()?;
    }
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if let Some(i) = args.iter().position(|a| a == "--render-preview") {
        let dir = args
            .get(i + 1)
            .filter(|d| !d.is_empty())
            .ok_or("--render-preview 需要输出目录")?;
        return preview::render_all(dir.as_ref());
    }
    let Some(desktop) =
        desktop::DesktopIntegration::new(args.iter().any(|v| v == "--no-single-instance"))
    else {
        return Ok(());
    };
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let _guard = rt.enter();
    let settings = Arc::new(
        SettingsRepository::new(app_paths::resolve_settings_path()?).map_err(|e| e.to_string())?,
    );
    let actions = ActionService::new(settings.clone()).map_err(|e| e.to_string())?;
    let (tx, rx) = mpsc::channel();
    let sink = bridge::CpuiActionSink::new(rt.handle().clone(), tx);
    let app = app::PopperApp::new(settings, actions, sink, rx, desktop, desktop::flags(args))?;
    cpui::run_in_background(platform::window_options("Popper", false), app)
        .map_err(|e| e.to_string())
}
