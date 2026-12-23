//! Platform shell hooks, gated with cfg attributes. Only macOS is implemented for v0.1;
//! other targets fall back to Tauri defaults until their ports begin.

use tauri::{App, AppHandle, RunEvent, Window, WindowEvent};

use crate::settings::Settings;

#[cfg(target_os = "macos")]
mod macos;

pub fn setup(app: &mut App) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let settings = crate::settings::load_settings(app.handle());
        app.set_menu(macos::build_menu(app.handle(), &settings)?)?;
    }
    let _ = app;
    Ok(())
}

pub fn refresh_menu(app: &AppHandle, settings: &Settings) {
    #[cfg(target_os = "macos")]
    if let Ok(menu) = macos::build_menu(app, settings) {
        let _ = app.set_menu(menu);
    }
    let _ = (app, settings);
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    #[cfg(target_os = "macos")]
    macos::on_window_event(window, event);
    let _ = (window, event);
}

pub fn on_run_event(app: &AppHandle, event: RunEvent) {
    #[cfg(target_os = "macos")]
    macos::on_run_event(app, &event);
    let _ = (app, event);
}
