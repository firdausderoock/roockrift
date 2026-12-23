//! Roockrift desktop shell: registers commands, state and plugins.
//! All document processing happens in rift-core, locally.

mod commands;
mod fsutil;
mod jobs;
mod platform;
mod settings;

use tauri::Emitter;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::AppState::default())
        .setup(|app| {
            platform::setup(app)?;
            Ok(())
        })
        .on_menu_event(|app, event| {
            let _ = app.emit("rift://menu", event.id().0.as_str());
        })
        .on_window_event(platform::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::choose_source,
            commands::register_path,
            commands::example_sources,
            commands::preview,
            commands::validate_mapping,
            commands::start_compare,
            commands::read_page,
            commands::read_detail,
            commands::start_workbook,
            commands::rerun_pair,
            commands::export_report,
            commands::cancel_job,
            commands::close_job,
            settings::load_preferences,
            settings::save_preferences,
            settings::import_profile,
            settings::export_profile,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Roockrift")
        .run(platform::on_run_event);
}
