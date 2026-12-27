//! Platform layer. The real island runs on Windows; other targets only build
//! the CLI, the tests and the preview renderer.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod other {
    use std::path::{Path, PathBuf};

    pub enum Signal {
        Toggle,
        Settings,
        Quit,
    }
    pub fn attach_console() {}
    pub fn notify_running(_dir: &Path) {}
    pub fn signal_running(_s: Signal) -> bool {
        false
    }
    pub fn is_setup_exe() -> bool {
        false
    }
    pub fn install(_quiet: bool, _autostart: Option<bool>, _launch: bool) -> Result<(), String> {
        Err("Installing is only for Windows".into())
    }
    pub fn uninstall(_quiet: bool) -> Result<(), String> {
        Err("Installing is only for Windows".into())
    }
    pub fn run_app(_dir: PathBuf, _open_settings: bool, _relaunch: bool) -> Result<(), String> {
        Err("The island runs on Windows. Use --render-preview DIR to see it here.".into())
    }
}
#[cfg(not(windows))]
pub use other::*;
