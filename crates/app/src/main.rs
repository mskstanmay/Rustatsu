//! Rustatsu desktop app: a Tauri 2 shell around the Rust crates.
//!
//! All logic lives in Rust (`parsers`, `storage`); the UI in `ui/` is plain
//! HTML/JS talking to the commands in `commands.rs`. Remote images are proxied by
//! the `rimg` protocol in `images.rs`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod images;
mod state;

use tauri::Manager;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,rustatsu=debug".into()),
        )
        .init();

    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(state::AppState::new(data_dir)?);
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("rimg", images::handle)
        .invoke_handler(tauri::generate_handler![
            commands::sources,
            commands::source_meta,
            commands::browse,
            commands::details,
            commands::cached_manga,
            commands::pages,
            commands::save_progress,
            commands::history,
            commands::remove_history,
            commands::categories,
            commands::create_category,
            commands::set_favourite,
            commands::favourites,
            commands::import_backup,
            commands::frontend_log,
            commands::start_route,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Rustatsu");
}
