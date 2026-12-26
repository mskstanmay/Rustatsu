//! Titles on this computer: chapters the app downloaded, and comic archives or folders the
//! user added. Port of `LocalMangaRepository`, `LocalMangaParser`, `SingleMangaImporter` and
//! `DeleteReadChaptersUseCase`.
//!
//! A title is a folder or a `.cbz`/`.zip` file directly inside one of the folders in
//! [`Roots`]. With an `index.json` (written by this app and by Kotatsu) it keeps its identity
//! from the website; without one it belongs to the source [`LOCAL`].
//!
//! Chapters and pages are addressed by strings, since they pass through the UI:
//! - chapter: `<path>` (all images in there), `<path>|dir|<folder>` or `<path>|match|<regex>`
//! - page: `local:<path>|<entry>`

use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use rustatsu_model::{Manga, MangaChapter, OrderedSet, RATING_UNKNOWN, long_hash_code};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::commands::{CmdResult, PageDto};
use crate::ipc::{Id, Js};
use crate::state::AppState;

pub const LOCAL: &str = "LOCAL";
pub const PAGE_PREFIX: &str = "local:";
/// Folders with comics the user added, as a JSON list. They are only read.
pub const LOCAL_DIRS: &str = "local_manga_dirs";
/// Where downloads go, if not into the data directory.
pub const DOWNLOADS_DIR: &str = "local_storage";
pub const DELETE_READ: &str = "chapters_clear_auto";
const APP_ID: &str = "org.rustatsu.app";
const INDEX: &str = "index.json";
/// Folders inside folders: series, volume, chapter.
const MAX_DEPTH: usize = 4;

/// Folders the app reads titles from.
#[derive(Debug, Clone, Default)]
pub struct Roots {
    pub downloads: PathBuf,
    pub others: Vec<PathBuf>,
}

impl Roots {
    fn all(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.downloads).chain(&self.others)
    }

    /// Only files inside the known folders are read, whatever address the page asks for.
    fn check(&self, path: &Path) -> Result<PathBuf, String> {
        let path = path
            .canonicalize()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        self.all()
            .filter_map(|root| root.canonicalize().ok())
            .any(|root| path.starts_with(root))
            .then_some(path)
            .ok_or_else(|| "This file is outside the folders Rustatsu reads".into())
    }
}

fn extension(name: &str) -> String {
    let (_, extension) = name.rsplit_once('.').unwrap_or_default();
    extension.to_ascii_lowercase()
}

fn is_archive(name: &str) -> bool {
    matches!(extension(name).as_str(), "cbz" | "zip")
}

pub fn image_type(name: &str) -> Option<&'static str> {
    Some(match extension(name).as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        _ => return None,
    })
}

/// Sort key that puts "Page 2" before "Page 10". Port of `AlphanumComparator`.
fn natural_key(name: &str) -> Vec<(u8, u64, String)> {
    let mut key = Vec::new();
    let mut rest = name;
    while let Some(first) = rest.chars().next() {
        let digits = first.is_ascii_digit();
        let end = rest
            .find(|c: char| c.is_ascii_digit() != digits)
            .unwrap_or(rest.len());
        let (part, tail) = rest.split_at(end);
        key.push(match part.parse::<u64>() {
            Ok(n) if digits => (0, n, String::new()),
            _ => (1, 0, part.to_lowercase()),
        });
        rest = tail;
    }
    key
}

/// Files in a folder or archive, as paths with `/`, in reading order.
fn entries(path: &Path) -> std::io::Result<Vec<String>> {
    fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // Unfinished downloads and what other programs hide.
            if name.starts_with('.') {
                continue;
            }
            // Links are not followed: they can lead anywhere, also in circles.
            let kind = entry.file_type()?;
            if kind.is_dir() && depth < MAX_DEPTH {
                walk(&entry.path(), &format!("{prefix}{name}/"), depth + 1, out)?;
            } else if kind.is_file() {
                out.push(format!("{prefix}{name}"));
            }
        }
        Ok(())
    }
    let mut names = Vec::new();
    if path.is_dir() {
        walk(path, "", 1, &mut names)?;
    } else {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?).map_err(std::io::Error::other)?;
        for i in 0..zip.len() {
            if let Ok(file) = zip.by_index_raw(i)
                && file.is_file()
                && let Ok(name) = file.name()
                && !name.starts_with("__MACOSX/")
            {
                names.push(name.replace('\\', "/"));
            }
        }
    }
    names.sort_by_cached_key(|n| natural_key(n));
    Ok(names)
}

fn read_entry(path: &Path, name: &str) -> std::io::Result<Vec<u8>> {
    if path.is_dir() {
        let plain = Path::new(name)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
        if !plain {
            return Err(std::io::Error::other("not a file of this title"));
        }
        return std::fs::read(path.join(name));
    }
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?).map_err(std::io::Error::other)?;
    // The list above shows `/` where old Windows programs wrote `\`.
    let index = zip
        .index_for_name(name)
        .or_else(|| zip.index_for_name(&name.replace('/', "\\")))
        .ok_or(std::io::ErrorKind::NotFound)?;
    let mut file = zip.by_index(index).map_err(std::io::Error::other)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn folder_of(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// Splits a chapter address into its file and what to take from it.
fn split_chapter(url: &str) -> (&str, Option<(&str, &str)>) {
    let mut parts = url.splitn(3, '|');
    let path = parts.next().unwrap_or_default();
    (path, parts.next().zip(parts.next()))
}

/// Pages of a chapter with the source [`LOCAL`].
pub fn pages(roots: &Roots, chapter: &MangaChapter) -> Result<Vec<PageDto>, String> {
    let (path, part) = split_chapter(&chapter.url);
    roots.check(Path::new(path))?;
    let mut names = entries(Path::new(path)).map_err(|e| e.to_string())?;
    names.retain(|n| image_type(n).is_some());
    match part {
        Some(("dir", folder)) => names.retain(|n| folder_of(n) == folder),
        Some(("match", pattern)) => {
            let pattern = regex::Regex::new(&format!("^(?:{pattern})$")).map_err(|e| e.to_string())?;
            // Kotatsu compares the file name up to the first dot.
            names.retain(|n| {
                let file = n.rsplit('/').next().unwrap_or_default();
                pattern.is_match(file.split('.').next().unwrap_or_default())
            });
        }
        _ => {}
    }
    Ok(names
        .into_iter()
        .map(|name| PageDto {
            id: long_hash_code(&format!("{}/{name}", chapter.id)),
            url: format!("{PAGE_PREFIX}{path}|{name}"),
        })
        .collect())
}

/// Reads a page or cover by its address without the prefix.
pub fn read_page(roots: &Roots, address: &str) -> Result<(Vec<u8>, &'static str), String> {
    let (path, name) = address.split_once('|').ok_or("Not a page")?;
    let mime = image_type(name).ok_or("Not an image")?;
    let path = roots.check(Path::new(path))?;
    let bytes = read_entry(&path, name).map_err(|e| e.to_string())?;
    Ok((bytes, mime))
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalTitle {
    #[serde(flatten)]
    pub manga: Manga,
    path: PathBuf,
    /// The app may delete it: it made it, or it lies in the downloads folder.
    removable: bool,
}

/// Titles read before, so opening a page does not unpack every archive again.
#[derive(Default)]
pub struct Cache(Mutex<HashMap<PathBuf, (SystemTime, LocalTitle)>>);

fn read_index(path: &Path) -> Option<Value> {
    // Most folders have none; an archive without one is told by its list of files.
    serde_json::from_slice(&read_entry(path, INDEX).ok()?).ok()
}

/// Chapters listed in an index. Those whose file is gone are left out.
fn indexed_chapters(path: &Path, index: &Value) -> Vec<MangaChapter> {
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let mut chapters: Vec<_> = index["chapters"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(id, info)| {
            let whole = path.to_string_lossy();
            let url = match info["file"].as_str() {
                Some(file) => {
                    let file = path.join(file);
                    file.is_file().then(|| file.to_string_lossy().into_owned())?
                }
                None => format!("{whole}|match|{}", info["entries"].as_str()?),
            };
            Some(MangaChapter {
                id: id.parse().ok()?,
                title: text(&info["name"]),
                number: info["number"].as_f64().unwrap_or(0.0) as f32,
                volume: info["volume"].as_i64().unwrap_or(0) as i32,
                url,
                scanlator: text(&info["scanlator"]),
                upload_date: info["uploadDate"].as_i64().unwrap_or(0),
                branch: text(&info["branch"]),
                source: LOCAL.into(),
            })
        })
        .collect();
    chapters.sort_by(|a, b| {
        a.number.total_cmp(&b.number).then_with(|| {
            natural_key(a.title.as_deref().unwrap_or_default())
                .cmp(&natural_key(b.title.as_deref().unwrap_or_default()))
        })
    });
    chapters
}

/// A title as described by its index. Names differ between Kotatsu and older versions.
fn indexed_title(index: &Value, chapters: Vec<MangaChapter>) -> Option<Manga> {
    let either = |a: &str, b: &str| {
        let value = &index[a];
        if value.is_null() { &index[b] } else { value }.clone()
    };
    let list = |value: Value| match value {
        Value::Null => Value::Array(Vec::new()),
        Value::String(s) => serde_json::json!([s]),
        other => other,
    };
    let mut tags = list(index["tags"].clone());
    for tag in tags.as_array_mut()? {
        if tag["source"].is_null() {
            tag["source"] = index["source"].clone();
        }
    }
    serde_json::from_value(serde_json::json!({
        "id": index["id"], "title": index["title"], "altTitles": list(either("alt_titles", "altTitles")),
        "url": index["url"], "publicUrl": either("public_url", "publicUrl"), "rating": index["rating"],
        "contentRating": either("content_rating", "contentRating"), "coverUrl": index["cover"],
        "largeCoverUrl": either("cover_large", "largeCoverUrl"), "description": index["description"],
        "state": index["state"], "source": index["source"], "authors": list(either("authors", "author")),
        "tags": tags, "chapters": chapters
    }))
    .ok()
}

fn readable_name(name: &str) -> String {
    let name = if is_archive(name) {
        name.rsplit_once('.').map_or(name, |(stem, _)| stem)
    } else {
        name
    };
    let name = name.replace('_', " ");
    let mut chars = name.trim().chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A title without an index: every folder with images and every archive is a chapter.
fn plain_title(path: &Path) -> Option<Manga> {
    let names = entries(path).ok()?;
    let whole = path.to_string_lossy();
    let title = readable_name(&path.file_name()?.to_string_lossy());
    let mut parts: Vec<(String, String)> = Vec::new();
    for name in &names {
        let (key, url) = if image_type(name).is_some() {
            let folder = folder_of(name);
            (folder.to_owned(), format!("{whole}|dir|{folder}"))
        } else if path.is_dir() && is_archive(name) {
            let file = path.join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
            (name.clone(), file.to_string_lossy().into_owned())
        } else {
            continue;
        };
        if !parts.iter().any(|(k, _)| *k == key) {
            parts.push((key, url));
        }
    }
    parts.sort_by_cached_key(|(key, _)| natural_key(key));
    let chapters: Vec<_> = parts
        .into_iter()
        .map(|(key, url)| MangaChapter {
            // Deviation: upstream counts positions into the id, so a new file would shift the
            // reading position.
            id: long_hash_code(&url),
            title: Some(match key.rsplit('/').next() {
                Some(last) if !last.is_empty() => readable_name(last),
                _ => title.clone(),
            }),
            number: 0.0,
            volume: 0,
            url,
            scanlator: None,
            upload_date: 0,
            branch: None,
            source: LOCAL.into(),
        })
        .collect();
    let first = chapters.first()?;
    let cover = match names.iter().find(|n| image_type(n).is_some()) {
        Some(name) => Some(format!("{PAGE_PREFIX}{whole}|{name}")),
        None => entries(Path::new(&first.url)).ok().and_then(|names| {
            let name = names.into_iter().find(|n| image_type(n).is_some())?;
            Some(format!("{PAGE_PREFIX}{}|{name}", first.url))
        }),
    };
    Some(Manga {
        id: long_hash_code(&whole),
        title,
        alt_titles: OrderedSet::new(),
        url: whole.clone().into_owned(),
        public_url: String::new(),
        rating: RATING_UNKNOWN,
        content_rating: None,
        cover_url: cover,
        tags: OrderedSet::new(),
        state: None,
        authors: OrderedSet::new(),
        large_cover_url: None,
        description: None,
        chapters: Some(chapters),
        source: LOCAL.into(),
    })
}

fn read_title(path: &Path, in_downloads: bool) -> Option<LocalTitle> {
    let name = path.file_name()?.to_string_lossy();
    if name.starts_with('.') || !(path.is_dir() || is_archive(&name)) {
        return None;
    }
    let index = read_index(path);
    let own = index.as_ref().is_some_and(|i| i["app_id"] == APP_ID);
    let manga = match &index {
        Some(index) => indexed_title(index, indexed_chapters(path, index))?,
        None => plain_title(path)?,
    };
    manga.chapters.as_ref().filter(|c| !c.is_empty())?;
    Some(LocalTitle {
        manga,
        path: path.to_owned(),
        removable: in_downloads || own,
    })
}

/// Every title in the known folders, by name.
pub fn titles(roots: &Roots, cache: &Cache) -> Vec<LocalTitle> {
    let mut found: Vec<LocalTitle> = Vec::new();
    let mut cached = cache.0.lock().unwrap_or_else(|e| e.into_inner());
    let mut seen = HashMap::new();
    for root in roots.all() {
        let Ok(dir) = std::fs::read_dir(root) else {
            continue;
        };
        for path in dir.flatten().map(|e| e.path()) {
            // The time of a folder says nothing about the files further down, but the app
            // and Kotatsu rewrite the index with every change.
            let stamp = if path.is_dir() {
                path.join(INDEX)
            } else {
                path.clone()
            };
            let stamp = std::fs::metadata(stamp).and_then(|m| m.modified()).ok();
            let known = cached.remove(&path).filter(|(time, _)| Some(*time) == stamp);
            let title = match known {
                Some((_, title)) => title,
                None => match read_title(&path, *root == roots.downloads) {
                    Some(title) => title,
                    None => continue,
                },
            };
            if let Some(stamp) = stamp {
                seen.insert(path, (stamp, title.clone()));
            }
            // The same title may lie in two folders.
            match found.iter_mut().find(|t| t.manga.id == title.manga.id) {
                Some(first) => {
                    let chapters = first.manga.chapters.get_or_insert_default();
                    for c in title.manga.chapters.into_iter().flatten() {
                        if !chapters.iter().any(|x| x.id == c.id) {
                            chapters.push(c);
                        }
                    }
                }
                None => found.push(title),
            }
        }
    }
    *cached = seen;
    found.sort_by_cached_key(|t| natural_key(&t.manga.title));
    found
}

pub fn find(state: &AppState, id: i64) -> CmdResult<Option<LocalTitle>> {
    Ok(state.local_titles()?.into_iter().find(|t| t.manga.id == id))
}

#[tauri::command]
pub async fn local_downloads(state: State<'_, AppState>) -> CmdResult<Js<Vec<LocalTitle>>> {
    Ok(Js(state.local_titles()?))
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pick {
    Folder,
    Comics,
    Backup,
}

/// Lets the user choose files or a folder, beginning in `start`. Returns nothing if they cancel.
#[tauri::command]
pub async fn pick_paths(
    app: AppHandle,
    kind: Pick,
    title: String,
    start: Option<PathBuf>,
) -> CmdResult<Vec<String>> {
    let mut dialog = app.dialog().file().set_title(title);
    if let Some(start) = start.filter(|dir| dir.is_dir()) {
        dialog = dialog.set_directory(start);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || match kind {
        // Android filters by type and has none for .cbz; other files are refused when they are read.
        #[cfg(mobile)]
        Pick::Comics => dialog.blocking_pick_files(),
        #[cfg(mobile)]
        Pick::Backup => dialog.blocking_pick_file().map(|p| vec![p]),
        Pick::Folder => crate::platform::pick_folder(dialog).map(|p| vec![p]),
        #[cfg(desktop)]
        Pick::Comics => dialog
            .add_filter("Comic archives", &["cbz", "zip"])
            .blocking_pick_files(),
        #[cfg(desktop)]
        Pick::Backup => dialog
            .add_filter("Backups", &["zip"])
            .blocking_pick_file()
            .map(|p| vec![p]),
    })
    .await
    .map_err(|e| e.to_string())?;
    let paths = crate::platform::picked(&app, picked.unwrap_or_default())?;
    Ok(paths.iter().map(|p| p.to_string_lossy().into_owned()).collect())
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_file() {
        std::fs::copy(from, to)?;
        return Ok(());
    }
    for name in entries(from)? {
        let target = to.join(&name);
        std::fs::create_dir_all(target.parent().unwrap_or(to))?;
        std::fs::copy(from.join(&name), target)?;
    }
    Ok(())
}

/// Copies one archive or folder into the downloads folder and returns its name.
fn import(roots: &Roots, from: &Path) -> Result<String, String> {
    let shown = from.display();
    let name = from.file_name().ok_or("Choose a file or a folder")?;
    if roots.check(from).is_ok() {
        return Err(format!("{shown} is already in a folder Rustatsu reads"));
    }
    let title = read_title(from, true).ok_or_else(|| format!("No pages were found in {shown}"))?;
    let target = roots.downloads.join(name);
    if target.exists() {
        return Err(format!("“{}” is already there", target.display()));
    }
    // Under a name the app ignores until everything is copied.
    let part = roots
        .downloads
        .join(format!(".import-{}", name.to_string_lossy()));
    let copied = copy_all(from, &part).and_then(|()| std::fs::rename(&part, &target));
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::remove_dir_all(&part);
        return Err(format!("{shown}: {e}"));
    }
    Ok(title.manga.title)
}

#[derive(Serialize)]
pub struct ImportResult {
    imported: Vec<String>,
    errors: Vec<String>,
}

#[tauri::command]
pub async fn import_local(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<ImportResult> {
    let roots = state.roots()?;
    tauri::async_runtime::spawn_blocking(move || {
        let mut result = ImportResult {
            imported: Vec::new(),
            errors: Vec::new(),
        };
        for path in paths {
            match import(&roots, Path::new(&path)) {
                Ok(title) => result.imported.push(title),
                Err(e) => result.errors.push(e),
            }
        }
        result
    })
    .await
    .map_err(|e| e.to_string().into())
}

/// Deletes one downloaded chapter file and its entry in the index.
fn delete_chapter_file(titles: &[LocalTitle], path: &Path) -> Result<(), String> {
    let wanted = path.canonicalize().map_err(|e| e.to_string())?;
    let title = titles
        .iter()
        .find(|t| {
            t.removable
                && t.path
                    .canonicalize()
                    .is_ok_and(|root| root != wanted && wanted.starts_with(root))
        })
        .filter(|_| wanted.is_file() && is_archive(&wanted.to_string_lossy()))
        .ok_or("Not a downloaded chapter")?;
    std::fs::remove_file(&wanted).map_err(|e| e.to_string())?;
    let index_path = title.path.join(INDEX);
    let Some(mut index) = read_index(&title.path) else {
        return Ok(());
    };
    let name = wanted.file_name().and_then(|n| n.to_str());
    if let Some(chapters) = index["chapters"].as_object_mut() {
        chapters.retain(|_, c| c["file"].as_str() != name);
    }
    let bytes = serde_json::to_vec_pretty(&index).map_err(|e| e.to_string())?;
    std::fs::write(&index_path, bytes).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn delete_download(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    Ok(delete_chapter_file(&state.local_titles()?, Path::new(&path))?)
}

/// Deletes a title with all its chapters. Only what lies in the downloads folder, or was
/// downloaded by the app, can go.
#[tauri::command(async)]
pub fn delete_local_title(state: State<'_, AppState>, id: Id) -> CmdResult<()> {
    let title = find(state.inner(), id.0)?.ok_or("This title is no longer there")?;
    if !title.removable {
        return Err("Rustatsu does not delete files in your own folders".into());
    }
    let result = if title.path.is_dir() {
        std::fs::remove_dir_all(&title.path)
    } else {
        std::fs::remove_file(&title.path)
    };
    result.map_err(|e| e.to_string().into())
}

/// Files of the chapters before the one being read, in the same translation. Port of
/// `getDeletionTask`.
fn read_chapters(title: &LocalTitle, listed: &[MangaChapter], current: i64) -> Vec<PathBuf> {
    let local = title.manga.chapters.as_deref().unwrap_or_default();
    let all = if listed.is_empty() { local } else { listed };
    let Some(reading) = all.iter().find(|c| c.id == current) else {
        return Vec::new();
    };
    all.iter()
        .filter(|c| c.branch == reading.branch)
        .take_while(|c| c.id != current)
        .filter_map(|c| local.iter().find(|l| l.id == c.id))
        .filter(|c| !c.url.contains('|'))
        .map(|c| PathBuf::from(&c.url))
        .collect()
}

/// Deletes downloaded chapters the user has read, of one title or of all.
#[tauri::command(async)]
pub fn delete_read_chapters(state: State<'_, AppState>, manga_id: Option<Id>) -> CmdResult<usize> {
    let titles = state.local_titles()?;
    let mut count = 0;
    for title in titles.iter().filter(|t| t.removable) {
        let id = title.manga.id;
        if manga_id.is_some_and(|wanted| wanted.0 != id) {
            continue;
        }
        let (history, stored) = state.db(|db| Ok((db.history_for(id)?, db.get_manga(id)?)))?;
        let Some(history) = history else { continue };
        let listed = stored.and_then(|m| m.chapters).unwrap_or_default();
        for path in read_chapters(title, &listed, history.chapter_id) {
            match delete_chapter_file(&titles, &path) {
                Ok(()) => count += 1,
                Err(e) => tracing::warn!("deleting a read chapter: {e}"),
            }
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn temp(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!("rustatsu-local-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("downloads")).unwrap();
        Temp(dir)
    }
    fn write(path: PathBuf, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }
    fn roots(dir: &Temp) -> Roots {
        Roots {
            downloads: dir.0.join("downloads"),
            others: vec![dir.0.join("mine")],
        }
    }
    fn names(title: &LocalTitle) -> Vec<&str> {
        let chapters = title.manga.chapters.as_ref().unwrap();
        chapters.iter().map(|c| c.title.as_deref().unwrap()).collect()
    }

    #[test]
    fn folders_and_archives_become_titles() {
        let dir = temp("plain");
        let mine = dir.0.join("mine");
        write(
            mine.join("some_series/Chapter 10.cbz"),
            &archive(&[("1.jpg", "ten")]),
        );
        write(mine.join("some_series/Chapter 2/10.png"), b"b");
        write(mine.join("some_series/Chapter 2/9.png"), b"a");
        write(mine.join("some_series/notes.txt"), b"x");
        write(
            mine.join("One.cbz"),
            &archive(&[("v2/1.jpg", "2-1"), ("v1/2.jpg", "1-2"), ("v1/1.jpg", "1-1")]),
        );
        write(mine.join("empty/readme.txt"), b"");
        write(mine.join("broken.cbz"), b"not a zip");
        let roots = roots(&dir);
        let cache = Cache::default();
        let found = titles(&roots, &cache);
        let shown: Vec<_> = found.iter().map(|t| t.manga.title.as_str()).collect();
        assert_eq!(shown, ["One", "Some series"]);
        assert!(found.iter().all(|t| !t.removable && t.manga.source == LOCAL));
        assert_eq!(names(&found[0]), ["V1", "V2"]);
        assert_eq!(names(&found[1]), ["Chapter 2", "Chapter 10"]);

        let read = |chapter: &MangaChapter| {
            let pages = pages(&roots, chapter).unwrap();
            let read = |p: &PageDto| {
                read_page(&roots, p.url.strip_prefix(PAGE_PREFIX).unwrap())
                    .unwrap()
                    .0
            };
            pages
                .iter()
                .map(|p| String::from_utf8(read(p)).unwrap())
                .collect::<Vec<_>>()
        };
        let series = found[1].manga.chapters.as_ref().unwrap();
        assert_eq!(read(&series[0]), ["a", "b"]);
        assert_eq!(read(&series[1]), ["ten"]);
        assert_eq!(
            read(&found[0].manga.chapters.as_ref().unwrap()[0]),
            ["1-1", "1-2"]
        );
        let cover = found[1].manga.cover_url.as_ref().unwrap();
        assert!(read_page(&roots, cover.strip_prefix(PAGE_PREFIX).unwrap()).is_ok());
        // From the cache the second time.
        assert_eq!(titles(&roots, &cache).len(), 2);
    }

    #[test]
    fn only_known_folders_are_read() {
        let dir = temp("bounds");
        write(dir.0.join("secret/1.jpg"), b"x");
        write(dir.0.join("mine/a/1.jpg"), b"x");
        let roots = roots(&dir);
        let address = |p: &str, e: &str| format!("{}|{e}", dir.0.join(p).display());
        assert!(read_page(&roots, &address("mine/a", "1.jpg")).is_ok());
        assert!(read_page(&roots, &address("secret", "1.jpg")).is_err());
        assert!(read_page(&roots, &address("mine/a", "../../secret/1.jpg")).is_err());
        assert!(read_page(&roots, &address("mine/../secret", "1.jpg")).is_err());
        assert!(read_page(&roots, &address("mine/a", "1.txt")).is_err());
    }

    /// The single-file format Kotatsu writes.
    #[test]
    fn kotatsu_archives_keep_their_identity() {
        let index = r#"{"id":5,"title":"T","title_alt":null,"url":"/t","public_url":"https://x.test/t","author":"A",
            "cover":"","rating":0.5,"source":"MANGAPILL","tags":[{"key":"k","title":"K"}],"chapters":{
            "7":{"number":1,"volume":0,"url":"/1","name":"First","uploadDate":3,"entries":"00000007_\\d+"},
            "8":{"number":2,"volume":0,"url":"/2","name":"Second","uploadDate":4,"entries":"00000008_\\d+"}},
            "app_id":"org.koitharu.kotatsu","app_version":1}"#;
        let dir = temp("kotatsu");
        write(
            dir.0.join("downloads/T.cbz"),
            &archive(&[
                ("index.json", index),
                ("00000007_001.jpg", "a"),
                ("00000008_001.jpg", "b"),
                ("00000007_002.jpg", "c"),
            ]),
        );
        let roots = roots(&dir);
        let found = titles(&roots, &Cache::default());
        assert_eq!(
            (found[0].manga.id, found[0].manga.source.as_str()),
            (5, "MANGAPILL")
        );
        assert!(found[0].manga.authors.contains("A"));
        assert_eq!(names(&found[0]), ["First", "Second"]);
        let first = &found[0].manga.chapters.as_ref().unwrap()[0];
        assert_eq!(pages(&roots, first).unwrap().len(), 2);
    }

    #[test]
    fn importing_copies_and_never_overwrites() {
        let dir = temp("import");
        let roots = roots(&dir);
        write(dir.0.join("elsewhere/Book.cbz"), &archive(&[("1.jpg", "x")]));
        write(dir.0.join("elsewhere/Folder/ch/1.jpg"), b"x");
        write(dir.0.join("elsewhere/None/a.txt"), b"x");
        assert_eq!(import(&roots, &dir.0.join("elsewhere/Book.cbz")).unwrap(), "Book");
        assert_eq!(import(&roots, &dir.0.join("elsewhere/Folder")).unwrap(), "Folder");
        assert!(import(&roots, &dir.0.join("elsewhere/Book.cbz")).is_err());
        assert!(import(&roots, &dir.0.join("elsewhere/None")).is_err());
        assert!(import(&roots, &dir.0.join("downloads/Book.cbz")).is_err());
        assert!(dir.0.join("elsewhere/Book.cbz").exists());
        let found = titles(&roots, &Cache::default());
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|t| t.removable));
    }

    #[test]
    fn read_chapters_are_deleted_with_their_entry() {
        let dir = temp("read");
        let title = dir.0.join("downloads/T");
        let index = r#"{"id":5,"title":"T","url":"/t","public_url":"","rating":-1,"source":"X","tags":[],"app_id":"org.rustatsu.app",
            "chapters":{"1":{"number":1,"file":"a.cbz"},"2":{"number":2,"file":"b.cbz"},"3":{"number":3,"file":"c.cbz"}}}"#;
        write(title.join("index.json"), index.as_bytes());
        for name in ["a.cbz", "b.cbz", "c.cbz"] {
            write(title.join(name), &archive(&[("1.jpg", "x")]));
        }
        write(dir.0.join("mine/own.cbz"), &archive(&[("1.jpg", "x")]));
        let roots = roots(&dir);
        let found = titles(&roots, &Cache::default());
        let t = found.iter().find(|t| t.manga.id == 5).unwrap();
        // The website lists a chapter between that was never downloaded.
        let listed: Vec<MangaChapter> = [1, 9, 2, 3]
            .iter()
            .map(|id| MangaChapter {
                id: *id,
                ..t.manga.chapters.as_ref().unwrap()[0].clone()
            })
            .collect();
        assert!(read_chapters(t, &listed, 77).is_empty());
        let old = read_chapters(t, &listed, 2);
        assert_eq!(old, [title.join("a.cbz")]);
        delete_chapter_file(&found, &old[0]).unwrap();
        assert!(!title.join("a.cbz").exists());
        let index: Value = read_index(&title).unwrap();
        assert_eq!(index["chapters"].as_object().unwrap().len(), 2);
        // The user's own files and the index itself stay.
        assert!(delete_chapter_file(&found, &dir.0.join("mine/own.cbz")).is_err());
        assert!(delete_chapter_file(&found, &title.join("index.json")).is_err());
    }

    #[test]
    fn numbers_sort_by_value() {
        let mut names = ["p10", "p2", "P1", "a/2", "a/10"];
        names.sort_by_cached_key(|n| natural_key(n));
        assert_eq!(names, ["a/2", "a/10", "P1", "p2", "p10"]);
    }
}
