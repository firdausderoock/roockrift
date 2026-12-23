//! macOS shell integration: the Roockrift app menu (About Roockrift, Settings), Command
//! shortcuts from the shared command registry, and Dock reopen after the last window closes.

use tauri::menu::{AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, RunEvent, Window, WindowEvent, Wry};

use crate::settings::{normalize_shortcut, Settings};

/// Convert a registry shortcut ("Mod+Shift+E") to a Tauri accelerator ("Cmd+Shift+E").
pub fn accelerator(shortcut: &str) -> Option<String> {
    let n = normalize_shortcut(shortcut)?;
    let parts: Vec<String> = n
        .split('+')
        .map(|p| match p {
            "Mod" => "Cmd".to_string(),
            "Ctrl" => "Ctrl".to_string(),
            "Alt" => "Alt".to_string(),
            "Shift" => "Shift".to_string(),
            "," => "Comma".to_string(),
            "." => "Period".to_string(),
            "/" => "Slash".to_string(),
            ";" => "Semicolon".to_string(),
            "[" => "BracketLeft".to_string(),
            "]" => "BracketRight".to_string(),
            "-" => "Minus".to_string(),
            "=" => "Equal".to_string(),
            "`" => "Backquote".to_string(),
            "'" => "Quote".to_string(),
            "ArrowUp" => "Up".to_string(),
            "ArrowDown" => "Down".to_string(),
            "ArrowLeft" => "Left".to_string(),
            "ArrowRight" => "Right".to_string(),
            other => other.to_string(),
        })
        .collect();
    Some(parts.join("+"))
}

pub fn build_menu(app: &AppHandle, settings: &Settings) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, label: &str| -> tauri::Result<MenuItem<Wry>> {
        let acc = settings.shortcuts.get(id).and_then(|s| accelerator(s));
        MenuItem::with_id(app, id, label, true, acc.as_deref())
    };
    let name = app.package_info().name.clone();
    let _ = AboutMetadata::default(); // native panel replaced by the in-app About view
    let app_menu = Submenu::with_items(
        app,
        &name,
        true,
        &[
            &item("about", &format!("About {name}"))?,
            &PredefinedMenuItem::separator(app)?,
            &item("settings", "Settings…")?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::services(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    let file = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &item("export", "Export JSON Report…")?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &item("search", "Find in Results")?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &item("nextChange", "Next Change")?,
            &item("previousChange", "Previous Change")?,
            &PredefinedMenuItem::separator(app)?,
            &item("palette", "Command Palette…")?,
            &PredefinedMenuItem::fullscreen(app, None)?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
        ],
    )?;
    Menu::with_items(app, &[&app_menu, &file, &edit, &view, &window])
}

/// Closing the last window hides it so the Dock icon can reopen it with state intact.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if window.label() == "main" {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}

pub fn on_run_event(app: &AppHandle, event: &RunEvent) {
    if let RunEvent::Reopen { .. } = event {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::accelerator;

    #[test]
    fn mod_maps_to_command() {
        assert_eq!(accelerator("Mod+F").as_deref(), Some("Cmd+F"));
        assert_eq!(accelerator("Mod+,").as_deref(), Some("Cmd+Comma"));
        assert_eq!(accelerator("Mod+Shift+E").as_deref(), Some("Cmd+Shift+E"));
        assert_eq!(accelerator("Shift+F8").as_deref(), Some("Shift+F8"));
        assert_eq!(accelerator("bogus"), None);
    }
}
