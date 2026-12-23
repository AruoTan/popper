//! Capture algorithms and native Windows services.
pub mod activation;
pub mod bitmap;
pub mod color;
pub mod hit_test;
pub mod pins;
pub mod scroll;
pub mod types;
pub use types::*;

#[cfg(target_os = "windows")]
pub mod accessibility;
#[cfg(any(target_os = "windows", test))]
pub mod animations;
#[cfg(target_os = "windows")]
pub mod clipboard;
#[cfg(target_os = "windows")]
pub mod platform;
#[cfg(target_os = "windows")]
pub mod recognition;
#[cfg(target_os = "windows")]
pub mod recording;
#[cfg(not(target_os = "windows"))]
pub mod recording {
    pub mod timeline;
}

#[cfg(target_os = "windows")]
pub use animations::{
    recover_pending as recover_animation_settings,
    run_if_requested as run_animation_recovery_if_requested,
};
#[cfg(target_os = "windows")]
pub use recognition::run_helper_if_requested;
