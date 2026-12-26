//! What computers and phones do differently: links, folders and the full screen.

use tauri::AppHandle;

use crate::commands::CmdResult;

pub use imp::*;

/// Gives Android's own bars the colour (`#rrggbb`) of the page next to them; `dark` if it is a dark one.
#[tauri::command(async)]
pub fn colour_system_bars(app: AppHandle, colour: String, dark: bool) -> CmdResult<()> {
    imp::device(
        &app,
        "colourBars",
        serde_json::json!({ "colour": colour, "dark": dark }),
    )
}

/// While the reader is open: whether the volume keys turn pages, and whether the screen stays on.
#[tauri::command(async)]
pub fn set_reading(app: AppHandle, volume_keys: bool, keep_awake: bool) -> CmdResult<()> {
    imp::device(
        &app,
        "setReading",
        serde_json::json!({ "volumeKeys": volume_keys, "keepAwake": keep_awake }),
    )
}

#[cfg(desktop)]
mod imp {
    use std::path::{Path, PathBuf};

    use tauri::{AppHandle, WebviewWindow};
    use tauri_plugin_dialog::{FileDialogBuilder, FilePath};

    use crate::commands::CmdResult;

    /// Only Android has these.
    pub fn device(_app: &AppHandle, _what: &str, _how: serde_json::Value) -> CmdResult<()> {
        Ok(())
    }

    /// Opens a web address in the default browser.
    pub fn open_url(_app: &AppHandle, url: &str) -> CmdResult<()> {
        open::that_detached(url).map_err(|e| e.to_string().into())
    }

    pub fn open_folder(folder: &Path) -> CmdResult<()> {
        open::that_detached(folder).map_err(|e| e.to_string().into())
    }

    pub fn set_fullscreen(window: &WebviewWindow, fullscreen: bool) -> CmdResult<()> {
        window
            .set_fullscreen(fullscreen)
            .map_err(|e| e.to_string().into())
    }

    pub fn pick_folder(dialog: FileDialogBuilder<tauri::Wry>) -> Option<FilePath> {
        dialog.blocking_pick_folder()
    }

    /// Paths of files the user picked, to read them from.
    pub fn picked(_app: &AppHandle, files: Vec<FilePath>) -> CmdResult<Vec<PathBuf>> {
        Ok(files.into_iter().filter_map(|f| f.into_path().ok()).collect())
    }

    /// Where the user wants to save a file, for [`write`].
    pub fn target(file: FilePath) -> CmdResult<PathBuf> {
        file.into_path().map_err(|e| e.to_string().into())
    }

    /// Writes the whole file or leaves an older one as it was.
    pub fn write(_app: &AppHandle, path: &Path, bytes: &[u8]) -> CmdResult<()> {
        crate::backups::store(path, bytes).map_err(|e| format!("{}: {e}", path.display()).into())
    }
}

#[cfg(target_os = "android")]
mod imp {
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Serialize};
    use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
    use tauri::{AppHandle, Manager, WebviewWindow, Wry};
    use tauri_plugin_dialog::{FileDialogBuilder, FilePath};
    use tauri_plugin_fs::{FsExt, OpenOptions};
    use tauri_plugin_opener::OpenerExt;

    use crate::commands::CmdResult;

    /// The app's own Kotlin code, `DevicePlugin.kt`.
    struct Device(PluginHandle<Wry>);

    pub fn init() -> TauriPlugin<Wry> {
        Builder::new("device")
            .setup(|app, api| {
                let handle = api.register_android_plugin("org.rustatsu.app", "DevicePlugin")?;
                app.manage(Device(handle));
                Ok(())
            })
            .build()
    }

    /// Calls the Kotlin code. It answers on the thread of the window, so commands that use this are `async`.
    pub fn device(app: &AppHandle, what: &str, how: serde_json::Value) -> CmdResult<()> {
        app.state::<Device>()
            .0
            .run_mobile_plugin::<serde_json::Value>(what, how)
            .map(|_| ())
            .map_err(|e| e.to_string().into())
    }

    /// Opens a web address in the default browser.
    pub fn open_url(app: &AppHandle, url: &str) -> CmdResult<()> {
        app.opener()
            .open_url(url, None::<&str>)
            .map_err(|e| e.to_string().into())
    }

    /// The app's folders are private to it, so there is nothing a file manager could show.
    pub fn open_folder(_folder: &Path) -> CmdResult<()> {
        Err("Android does not show the folders of an app".into())
    }

    /// Hides the bars of the system.
    pub fn set_fullscreen(window: &WebviewWindow, fullscreen: bool) -> CmdResult<()> {
        device(
            window.app_handle(),
            "setFullscreen",
            serde_json::json!({ "on": fullscreen }),
        )
    }

    /// Tauri has no folder picker for Android, and the app could not read the folder by path anyway.
    pub fn pick_folder(_dialog: FileDialogBuilder<Wry>) -> Option<FilePath> {
        None
    }

    #[derive(Serialize)]
    struct Address {
        uri: String,
    }

    #[derive(Deserialize)]
    struct DisplayName {
        name: Option<String>,
    }

    /// Android names picked files by `content://` addresses, which only the system can read. They are copied into the
    /// app's cache under their own names; the copies of the last time go.
    pub fn picked(app: &AppHandle, files: Vec<FilePath>) -> CmdResult<Vec<PathBuf>> {
        let cache = app.path().app_cache_dir().map_err(|e| e.to_string())?;
        let folder = cache.join("picked");
        let _ = std::fs::remove_dir_all(&folder);
        let mut paths = Vec::new();
        for (n, file) in files.into_iter().enumerate() {
            let FilePath::Url(url) = &file else {
                paths.extend(file.into_path().ok());
                continue;
            };
            let answer: DisplayName = app
                .state::<Device>()
                .0
                .run_mobile_plugin("displayName", Address { uri: url.to_string() })
                .map_err(|e| e.to_string())?;
            // The name comes from another app and must not lead out of the folder.
            let name = answer.name.unwrap_or_default();
            let name = Path::new(&name).file_name().unwrap_or("file".as_ref());
            // Two files may have the same name.
            let folder = folder.join(n.to_string());
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let path = folder.join(name);
            let mut from = app
                .fs()
                .open(file.clone(), OpenOptions::new().read(true).to_owned())
                .map_err(|e| e.to_string())?;
            let mut to = std::fs::File::create(&path).map_err(|e| e.to_string())?;
            std::io::copy(&mut from, &mut to).map_err(|e| e.to_string())?;
            paths.push(path);
        }
        Ok(paths)
    }

    /// Where the user wants to save a file, for [`write`]. May be a `content://` address.
    pub fn target(file: FilePath) -> CmdResult<PathBuf> {
        Ok(file.to_string().into())
    }

    pub fn write(app: &AppHandle, path: &Path, bytes: &[u8]) -> CmdResult<()> {
        let address = path.to_string_lossy();
        if !address.starts_with("content:") {
            return crate::backups::store(path, bytes).map_err(|e| format!("{address}: {e}").into());
        }
        let url = tauri::Url::parse(&address).map_err(|e| e.to_string())?;
        let mut options = OpenOptions::new();
        options.write(true).truncate(true);
        app.fs()
            .open(FilePath::Url(url), options)
            .and_then(|mut file| file.write_all(bytes))
            .map_err(|e| format!("The file could not be saved: {e}").into())
    }
}
