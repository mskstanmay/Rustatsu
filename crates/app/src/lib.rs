//! The Rustatsu app: a Tauri 2 shell around the Rust crates. A library, because Android loads the app as one;
//! on computers `main.rs` runs it.
//!
//! All logic lives in Rust (`parsers`, `storage`); the UI in `ui/` is plain
//! HTML/JS talking to the commands in `commands.rs`. Remote images are proxied by
//! the `rimg` protocol in `images.rs`.

mod backups;
mod browser;
mod commands;
mod downloads;
mod explore;
mod images;
mod ipc;
mod library;
mod local;
mod lock;
mod network;
mod notify;
mod platform;
mod presence;
mod privacy;
mod scrobbling;
mod state;
mod stats;
mod suggestions;
mod sync;
mod tracker;
mod update;
#[cfg(desktop)]
mod window;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if std::env::args().nth(1).as_deref() == Some(update::VERSION_FLAG) {
        println!("{}", update::VERSION);
        return;
    }
    #[cfg(target_os = "linux")]
    prepare_webkit();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,rustatsu=debug".into()),
        )
        .init();

    let builder = tauri::Builder::default()
        // Only used from Rust; the page has no permission for it.
        .plugin(tauri_plugin_dialog::init());
    #[cfg(target_os = "android")]
    let builder = builder
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(platform::init());
    builder
        .setup(|app| {
            // Development aid: a separate library and browser profile for test runs.
            let test_dir = std::env::var_os("RUSTATSU_DATA_DIR").map(std::path::PathBuf::from);
            let data_dir = match &test_dir {
                Some(dir) => dir.clone(),
                None => app.path().app_data_dir()?,
            };
            // Use a dedicated persistent WebView2 profile. The default EBWebView profile can
            // remain locked by a helper from an earlier run and fail with 0x800700AA.
            let webview_dir = match &test_dir {
                Some(dir) => dir.join("webview"),
                None => app.path().app_local_data_dir()?.join("webview"),
            };
            let state = state::AppState::new(data_dir.clone(), webview_dir.clone())?;
            let proxy = state.browser_proxy.clone();
            app.manage(state);
            let config = app
                .config()
                .app
                .windows
                .first()
                .expect("main window configuration");
            let mut builder =
                tauri::WebviewWindowBuilder::from_config(app, config)?.data_directory(webview_dir);
            if test_dir.is_some() {
                // So a test window is never mistaken for the real library.
                builder = builder.title("Rustatsu (test data)");
            }
            if let Some(proxy) = proxy {
                // For websites opened later; this window only shows the app itself.
                builder = builder.proxy_url(proxy);
            }
            // Drives the app in `ui-tests/smoke/run.mjs`: only in debug builds, never with the real library.
            if cfg!(debug_assertions)
                && test_dir.is_some()
                && let Some(script) = std::env::var_os("RUSTATSU_TEST_SCRIPT")
            {
                builder = builder.initialization_script(std::fs::read_to_string(script)?);
            }
            #[cfg(desktop)]
            {
                // Shown once it is in its place, so it does not jump.
                let window = builder.visible(false).build()?;
                window::remember(&window, &data_dir);
                window.show()?;
            }
            #[cfg(mobile)]
            builder.build()?;
            update::clean_up(app.handle());
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("rimg", images::handle)
        .invoke_handler(guarded(tauri::generate_handler![
            commands::sources,
            explore::source_meta,
            commands::source_settings,
            commands::set_source_setting,
            explore::filter_options,
            browser::open_browser,
            browser::source_account,
            browser::source_username,
            browser::log_out,
            explore::browse,
            commands::details,
            commands::cached_manga,
            commands::pages,
            explore::related,
            explore::open_link,
            explore::saved_filters,
            explore::save_filter,
            explore::delete_filter,
            network::network_settings,
            network::set_network_settings,
            network::test_connection,
            backups::auto_backup,
            backups::import_backup,
            backups::export_backup,
            backups::pick_backup_target,
            browser::clear_cookies,
            local::local_downloads,
            local::pick_paths,
            local::import_local,
            local::delete_download,
            local::delete_local_title,
            local::delete_read_chapters,
            downloads::download_chapters,
            downloads::retry_download,
            downloads::download_jobs,
            downloads::cancel_download,
            downloads::clear_downloads,
            tracker::check_updates,
            tracker::updates,
            tracker::unread_updates,
            tracker::mark_updates_read,
            commands::rename_category,
            commands::delete_category,
            commands::set_category_track,
            commands::migrate_manga,
            commands::bookmarks,
            commands::manga_bookmarks,
            commands::add_bookmark,
            commands::remove_bookmark,
            commands::source_usage,
            commands::set_source_pinned,
            commands::mark_source_used,
            commands::set_source_enabled,
            commands::switched_off_sources,
            commands::set_fullscreen,
            platform::colour_system_bars,
            platform::set_reading,
            commands::open_external,
            commands::open_folder,
            commands::default_folders,
            commands::storage_usage,
            commands::save_page,
            commands::clear_image_cache,
            commands::save_progress,
            commands::history,
            commands::remove_history,
            commands::restore_history,
            commands::mark_completed,
            commands::mark_current,
            commands::categories,
            commands::create_category,
            commands::set_favourite,
            commands::library,
            commands::set_favourite_pinned,
            commands::set_category_order,
            commands::set_category_visible,
            commands::reorder_categories,
            commands::clear_history,
            commands::manga_prefs,
            commands::set_manga_prefs,
            commands::title_overrides,
            commands::time_per_page,
            commands::app_settings,
            commands::set_app_setting,
            commands::frontend_log,
            commands::start_route,
            commands::reader_closed,
            stats::reading_stats,
            stats::clear_stats,
            suggestions::suggestions,
            suggestions::refresh_suggestions,
            scrobbling::tracker_accounts,
            scrobbling::tracker_set_client,
            scrobbling::tracker_connect,
            scrobbling::tracker_cancel_login,
            scrobbling::tracker_log_in,
            scrobbling::tracker_log_out,
            scrobbling::tracker_links,
            scrobbling::tracker_search,
            scrobbling::tracker_link,
            scrobbling::tracker_update,
            scrobbling::tracker_unlink,
            sync::sync_state,
            sync::sync_connect,
            sync::sync_disconnect,
            sync::sync_now,
            lock::lock_state,
            lock::unlock,
            lock::lock_now,
            lock::set_lock_password,
            update::update_state,
            update::update_app,
            update::restart_app,
        ]))
        .build(tauri::generate_context!())
        .expect("error while starting Rustatsu")
        .run(|_app, _event| {
            #[cfg(desktop)]
            if let tauri::RunEvent::Exit = _event {
                update::on_exit(_app);
            }
        });
}

/// WebKitGTK shares pictures with the graphics card in a way (DMA-BUF) that NVIDIA's own driver often does not
/// support. The window then stays empty, so on these computers the app starts again with the slower way.
#[cfg(target_os = "linux")]
fn prepare_webkit() {
    use std::os::unix::process::CommandExt;
    const SETTING: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    if !std::path::Path::new("/proc/driver/nvidia/version").exists() || std::env::var_os(SETTING).is_some() {
        return;
    }
    if let Ok(program) = std::env::current_exe() {
        // Only comes back if it did not work; then the app goes on as it is.
        let error = std::process::Command::new(program)
            .args(std::env::args_os().skip(1))
            .env(SETTING, "1")
            .exec();
        eprintln!("starting again for the NVIDIA driver: {error}");
    }
}

/// Refuses commands while the app is locked (`lock.rs`).
fn guarded(
    handler: impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    move |invoke| {
        let locked = invoke
            .message
            .webview_ref()
            .state::<state::AppState>()
            .lock
            .is_locked();
        if locked && !lock::allowed_while_locked(invoke.message.command()) {
            invoke
                .resolver
                .reject(commands::CmdError::from("Rustatsu is locked"));
            return true;
        }
        handler(invoke)
    }
}
