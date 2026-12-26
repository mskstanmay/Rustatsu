//! Chapter downloads: a persisted queue that writes CBZ archives with a
//! Kotatsu-compatible `index.json`. `local.rs` reads them back.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use rustatsu_model::{Manga, MangaChapter};
use rustatsu_parsers::MangaParser;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::commands::CmdResult;
use crate::ipc::Js;
use crate::notify::Notification;
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Queued,
    Downloading,
    Complete,
    Failed,
    Cancelled,
    /// The app was closed before the download finished.
    Interrupted,
}

impl Status {
    /// Waiting or running.
    fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Downloading)
    }
}

/// One chapter in the queue, as it is kept in the queue file.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Job {
    manga: Manga,
    chapter: MangaChapter,
    manga_title: String,
    chapter_title: String,
    total: usize,
    completed: usize,
    status: Status,
    path: Option<String>,
    error: Option<String>,
    #[serde(skip)]
    cancel: Arc<AtomicBool>,
}

type Jobs = BTreeMap<u64, Job>;

#[derive(Default)]
struct Batch {
    complete: usize,
    failed: usize,
    last_title: String,
}

/// All downloads since the list was last cleared.
pub struct Queue {
    file: PathBuf,
    jobs: Mutex<Jobs>,
    /// Chapters finished since the queue was last empty, for the notification.
    batch: Mutex<Batch>,
    /// One chapter at a time, so a long queue does not hammer the website.
    slot: tokio::sync::Semaphore,
}

impl Queue {
    /// Reads the queue file. The page asks for what was interrupted again (`resumeDownloads` in app.js).
    pub fn open(file: PathBuf) -> Self {
        let mut jobs: Jobs = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!("reading the download queue: {e}");
                Jobs::new()
            }),
            Err(_) => Jobs::new(),
        };
        for job in jobs.values_mut().filter(|j| j.status.is_active()) {
            job.status = Status::Interrupted;
            job.error = Some("App closed before this download finished".into());
        }
        Self {
            file,
            jobs: Mutex::new(jobs),
            batch: Mutex::default(),
            slot: tokio::sync::Semaphore::new(1),
        }
    }

    fn jobs(&self) -> CmdResult<MutexGuard<'_, Jobs>> {
        Ok(self.jobs.lock().map_err(|e| e.to_string())?)
    }

    /// Writes the queue file. Called when a status changes, not for every page: how far an
    /// interrupted chapter came does not matter, it starts again.
    fn persist(&self, jobs: &Jobs) {
        let Ok(bytes) = serde_json::to_vec(jobs) else {
            return;
        };
        let tmp = self.file.with_extension("json.tmp");
        if let Err(e) = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, &self.file)) {
            tracing::warn!("persisting download queue: {e}");
        }
    }

    /// Adds a chapter and returns its id, or `None` if it is waiting or running already.
    fn add(jobs: &mut Jobs, manga: &Manga, chapter: &MangaChapter) -> Option<u64> {
        if jobs
            .values()
            .any(|j| j.chapter.id == chapter.id && j.status.is_active())
        {
            return None;
        }
        // A new attempt replaces the finished or failed one.
        jobs.retain(|_, j| j.chapter.id != chapter.id);
        // Restored jobs keep their ids after a restart, so continue after the highest.
        let id = jobs.last_key_value().map_or(0, |(id, _)| *id) + 1;
        let job = Job {
            manga: manga.clone(),
            chapter: chapter.clone(),
            manga_title: manga.title.clone(),
            chapter_title: chapter.display_name(),
            total: 0,
            completed: 0,
            status: Status::Queued,
            path: None,
            error: None,
            cancel: Arc::default(),
        };
        jobs.insert(id, job);
        Some(id)
    }

    /// The job that waits longest.
    fn next(jobs: &Jobs) -> Option<(u64, Job)> {
        jobs.iter()
            .find(|(_, job)| job.status == Status::Queued)
            .map(|(id, job)| (*id, job.clone()))
    }

    fn update(&self, id: u64, change: impl FnOnce(&mut Job)) {
        if let Ok(mut jobs) = self.jobs.lock()
            && let Some(job) = jobs.get_mut(&id)
        {
            change(job);
        }
    }

    /// Records how a download ended. Returns the notification if the queue is empty now.
    fn finish(&self, id: u64, result: Result<PathBuf, Stop>) -> Option<Notification> {
        let mut jobs = self.jobs.lock().ok()?;
        let mut batch = self.batch.lock().ok()?;
        if let Some(job) = jobs.get_mut(&id) {
            match result {
                Ok(path) => {
                    batch.complete += 1;
                    batch.last_title = format!("{}, {}", job.manga_title, job.chapter_title);
                    job.status = Status::Complete;
                    job.path = Some(path.to_string_lossy().into_owned());
                }
                Err(Stop::Cancelled) => job.status = Status::Cancelled,
                Err(Stop::Failed(e)) => {
                    batch.failed += 1;
                    job.status = Status::Failed;
                    job.error = Some(e);
                }
            }
        }
        self.persist(&jobs);
        if jobs.values().any(|j| j.status.is_active()) {
            return None;
        }
        batch_summary(&std::mem::take(&mut *batch))
    }
}

/// Why a download ended early.
#[derive(Debug, PartialEq)]
enum Stop {
    Cancelled,
    Failed(String),
}

impl From<String> for Stop {
    fn from(e: String) -> Self {
        Self::Failed(e)
    }
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJobDto {
    id: String,
    manga_id: String,
    chapter_id: String,
    manga_title: String,
    chapter_title: String,
    total: usize,
    completed: usize,
    status: Status,
    path: Option<String>,
    error: Option<String>,
}

/// Queues chapters; they download one after another in the background.
#[tauri::command(async)]
pub fn download_chapters(
    app: AppHandle,
    state: State<'_, AppState>,
    manga: Js<Manga>,
    chapters: Js<Vec<MangaChapter>>,
) -> CmdResult<usize> {
    let count = chapters.0.len();
    enqueue(&app, state.inner(), manga.0, chapters.0)?;
    Ok(count)
}

/// Folder of a title. Two sources can use the same title, so a folder that already
/// belongs to another title gets the source name appended.
fn manga_dir(out_dir: &Path, manga: &Manga) -> PathBuf {
    let dir = out_dir.join(safe_name(&manga.title));
    let owner = std::fs::read(dir.join("index.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    match owner {
        Some(index) if index["source"] != manga.source.as_str() || index["url"] != manga.url.as_str() => {
            out_dir.join(safe_name(&format!("{} [{}]", manga.title, manga.source)))
        }
        _ => dir,
    }
}

/// Linux and macOS count the length of a name in bytes, of which a Japanese letter has three. This leaves room
/// for an ending such as ` (2).webp`. On Windows a name of 100 letters always fits, and existing folders keep theirs.
const MAX_NAME_BYTES: usize = if cfg!(windows) { 400 } else { 230 };

pub fn safe_name(name: &str) -> String {
    let mut bytes = 0;
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(100)
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= MAX_NAME_BYTES
        })
        .collect();
    let name = name.trim().trim_end_matches('.').trim_end();
    if name.is_empty() {
        "untitled".into()
    } else {
        name.to_owned()
    }
}

/// Queues chapters of one title. Those waiting or running already are left alone.
pub fn enqueue(
    app: &AppHandle,
    state: &AppState,
    mut manga: Manga,
    chapters: Vec<MangaChapter>,
) -> CmdResult<()> {
    if chapters.iter().any(|c| c.source != manga.source) {
        return Err("This chapter is already downloaded or belongs to another source".into());
    }
    // Refused now rather than when its turn comes.
    state.parser(&manga.source)?;
    // The queue file keeps one copy of the title per job; the chapter list is not needed.
    manga.chapters = None;
    let added = {
        let mut jobs = state.downloads.jobs()?;
        let added = chapters
            .iter()
            .filter_map(|c| Queue::add(&mut jobs, &manga, c))
            .count();
        state.downloads.persist(&jobs);
        added
    };
    for _ in 0..added {
        // Not `tokio::spawn`: outside the runtime it panics.
        tauri::async_runtime::spawn(run_next(app.clone(), Arc::clone(&state.downloads)));
    }
    Ok(())
}

/// Waits for a free slot, downloads the chapter that is next in line and records the result. Started once per
/// job, but which of them gets the slot first is up to the runtime, so none is tied to a job.
async fn run_next(app: AppHandle, queue: Arc<Queue>) {
    // Closed only when the app shuts down.
    let Ok(_permit) = queue.slot.acquire().await else {
        return;
    };
    let Some((id, job)) = queue.jobs.lock().ok().and_then(|jobs| Queue::next(&jobs)) else {
        return;
    };
    let result = download_job(app.state::<AppState>().inner(), &queue, id, &job).await;
    let summary = queue.finish(id, result);
    if let Some(n) = summary
        && !crate::notify::is_focused(&app)
        && crate::notify::enabled(&app, crate::notify::NOTIFY_DOWNLOADS)
    {
        crate::notify::show(&app, n);
    }
}

async fn download_job(state: &AppState, queue: &Queue, id: u64, job: &Job) -> Result<PathBuf, Stop> {
    let parser = state.parser(&job.manga.source).map_err(text)?;
    let files = Files::new(&state.roots().map_err(text)?.downloads, job);
    let result = download(queue, id, job, parser.as_ref(), &files).await;
    if result.is_err() {
        files.discard().await;
    }
    result.map(|()| files.archive)
}

/// Where one chapter goes.
#[derive(Clone)]
struct Files {
    /// Folder of the title.
    folder: PathBuf,
    /// Pages while the chapter is incomplete.
    pages: PathBuf,
    archive: PathBuf,
    archive_name: String,
}

impl Files {
    fn new(out_dir: &Path, job: &Job) -> Self {
        let folder = manga_dir(out_dir, &job.manga);
        let archive_name = format!("chapter-{}.cbz", job.chapter.id);
        Self {
            pages: folder.join(format!(".pages-{}", job.chapter.id)),
            archive: folder.join(&archive_name),
            folder,
            archive_name,
        }
    }

    fn unfinished_archive(&self) -> PathBuf {
        self.archive.with_extension("cbz.tmp")
    }

    async fn discard(&self) {
        let _ = tokio::fs::remove_dir_all(&self.pages).await;
        let _ = tokio::fs::remove_file(self.unfinished_archive()).await;
    }
}

async fn download(
    queue: &Queue,
    id: u64,
    job: &Job,
    parser: &dyn MangaParser,
    files: &Files,
) -> Result<(), Stop> {
    let go_on = || match job.cancel.load(Ordering::Relaxed) {
        true => Err(Stop::Cancelled),
        false => Ok(()),
    };
    go_on()?;
    let pages = parser.get_pages(&job.chapter).await.map_err(text)?;
    if pages.is_empty() {
        return Err(Stop::Failed("This chapter has no pages".into()));
    }
    queue.update(id, |job| {
        job.status = Status::Downloading;
        job.total = pages.len();
    });
    if files.pages.exists() {
        tokio::fs::remove_dir_all(&files.pages).await.map_err(text)?;
    }
    tokio::fs::create_dir_all(&files.pages).await.map_err(text)?;
    for (index, page) in pages.iter().enumerate() {
        go_on()?;
        let number = index + 1;
        let url = parser.get_page_url(page).await.map_err(text)?;
        let image = parser
            .load_image(&url)
            .await
            .map_err(|e| format!("page {number}: {e}"))?;
        let path = files
            .pages
            .join(format!("{number:03}.{}", extension(&image.mime)));
        tokio::fs::write(path, image.bytes).await.map_err(text)?;
        queue.update(id, |job| job.completed = number);
    }
    // Packing takes a while and must not hold up other work.
    let (files, manga, chapter) = (files.clone(), job.manga.clone(), job.chapter.clone());
    let pack = move || -> Result<(), String> {
        write_archive(&files)?;
        add_to_index(&files, &manga, &chapter)?;
        std::fs::remove_dir_all(&files.pages).map_err(text)
    };
    tauri::async_runtime::spawn_blocking(pack).await.map_err(text)??;
    Ok(())
}

fn extension(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or("") {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/avif" => "avif",
        _ => "img",
    }
}

/// Packs the pages, in order, and puts the archive in place once it is complete.
fn write_archive(files: &Files) -> Result<(), String> {
    let mut pages: Vec<PathBuf> = std::fs::read_dir(&files.pages)
        .and_then(|entries| entries.map(|e| e.map(|e| e.path())).collect())
        .map_err(text)?;
    // `001.jpg`, ..., `1000.jpg`: shorter names have lower numbers.
    pages.sort_by_cached_key(|p| {
        let name = p.file_stem().unwrap_or_default().to_owned();
        (name.len(), name)
    });
    let unfinished = files.unfinished_archive();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&unfinished).map_err(text)?);
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for page in pages {
        let name = page
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        zip.start_file(name, options).map_err(text)?;
        zip.write_all(&std::fs::read(&page).map_err(text)?)
            .map_err(text)?;
    }
    zip.finish().map_err(text)?;
    std::fs::rename(&unfinished, &files.archive).map_err(text)
}

/// Lists a chapter in the title's `index.json`, in the format of Kotatsu's `MangaIndex`.
fn add_to_index(files: &Files, manga: &Manga, chapter: &MangaChapter) -> Result<(), String> {
    let path = files.folder.join("index.json");
    let mut index: serde_json::Value = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(text)?,
        Err(_) => serde_json::json!({
            "id": manga.id, "title": manga.title, "alt_titles": manga.alt_titles,
            "url": manga.url, "public_url": manga.public_url, "authors": manga.authors,
            "cover": manga.cover_url, "description": manga.description, "rating": manga.rating,
            "content_rating": manga.content_rating, "state": manga.state, "source": manga.source,
            "cover_large": manga.large_cover_url, "tags": manga.tags, "chapters": {},
            "app_id": "org.rustatsu.app", "app_version": 1
        }),
    };
    let entry = serde_json::json!({
        "number": chapter.number, "volume": chapter.volume, "url": chapter.url,
        "name": chapter.title, "uploadDate": chapter.upload_date, "scanlator": chapter.scanlator,
        "branch": chapter.branch, "entries": ".*", "file": files.archive_name
    });
    index
        .get_mut("chapters")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or("invalid local index chapters")?
        .insert(chapter.id.to_string(), entry);
    let unfinished = path.with_extension("json.tmp");
    std::fs::write(&unfinished, serde_json::to_vec_pretty(&index).map_err(text)?).map_err(text)?;
    std::fs::rename(&unfinished, &path).map_err(text)
}

/// The notification for an emptied queue, `None` if everything was cancelled.
fn batch_summary(batch: &Batch) -> Option<Notification> {
    let chapters = |n: usize| format!("{n} chapter{}", if n == 1 { "" } else { "s" });
    let (title, body) = match (batch.complete, batch.failed) {
        (0, 0) => return None,
        (0, failed) => (
            "Download failed".into(),
            format!("{} could not be downloaded", chapters(failed)),
        ),
        (1, 0) => ("Download finished".into(), batch.last_title.clone()),
        (n, 0) => (
            "Downloads finished".into(),
            format!("{} ready to read offline", chapters(n)),
        ),
        (n, failed) => (
            "Downloads finished".into(),
            format!("{} ready, {failed} failed", chapters(n)),
        ),
    };
    Some(Notification {
        title,
        body,
        route: "#/downloads".into(),
    })
}

/// The job with an id as the page knows it.
fn find<'a>(jobs: &'a Jobs, id: &str) -> CmdResult<&'a Job> {
    let job = id.parse().ok().and_then(|id: u64| jobs.get(&id));
    Ok(job.ok_or_else(|| "unknown download".to_owned())?)
}

#[tauri::command(async)]
pub fn retry_download(app: AppHandle, state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let job = find(&*state.downloads.jobs()?, &id)?.clone();
    if job.status.is_active() || job.status == Status::Complete {
        return Err("download is not retryable".into());
    }
    enqueue(&app, state.inner(), job.manga, vec![job.chapter])
}

/// Removes everything that is not waiting or running from the queue list.
#[tauri::command(async)]
pub fn clear_downloads(state: State<'_, AppState>) -> CmdResult<()> {
    let mut jobs = state.downloads.jobs()?;
    jobs.retain(|_, j| j.status.is_active());
    state.downloads.persist(&jobs);
    Ok(())
}

/// Newest first.
#[tauri::command(async)]
pub fn download_jobs(state: State<'_, AppState>) -> CmdResult<Vec<DownloadJobDto>> {
    let jobs = state.downloads.jobs()?;
    let dto = |(id, j): (&u64, &Job)| DownloadJobDto {
        id: id.to_string(),
        manga_id: j.manga.id.to_string(),
        chapter_id: j.chapter.id.to_string(),
        manga_title: j.manga_title.clone(),
        chapter_title: j.chapter_title.clone(),
        total: j.total,
        completed: j.completed,
        status: j.status,
        path: j.path.clone(),
        error: j.error.clone(),
    };
    Ok(jobs.iter().rev().map(dto).collect())
}

/// The download stops before its next page.
#[tauri::command(async)]
pub fn cancel_download(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    find(&*state.downloads.jobs()?, &id)?
        .cancel
        .store(true, Ordering::Relaxed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emptied_queue_is_summed_up_once() {
        let batch = |complete, failed| {
            batch_summary(&Batch {
                complete,
                failed,
                last_title: "T, Chapter 1".into(),
            })
            .map(|n| n.body)
        };
        assert_eq!(batch(0, 0), None);
        assert_eq!(batch(1, 0).unwrap(), "T, Chapter 1");
        assert_eq!(batch(12, 0).unwrap(), "12 chapters ready to read offline");
        assert_eq!(batch(3, 1).unwrap(), "3 chapters ready, 1 failed");
        assert_eq!(batch(0, 1).unwrap(), "1 chapter could not be downloaded");
    }

    #[test]
    fn folder_names_are_safe_and_unique_per_source() {
        assert_eq!(safe_name(r#"What?: "A/B\C"..."#), "What__ _A_B_C_");
        assert_eq!(safe_name(" .. "), "untitled");
        let long = safe_name(&"漫".repeat(150));
        assert_eq!(long.chars().count(), if cfg!(windows) { 100 } else { 76 });

        let root = std::env::temp_dir().join(format!("rustatsu-test-{}", std::process::id()));
        let manga = |source: &str| -> Manga {
            serde_json::from_value(serde_json::json!({
                "id": 1, "title": "Same", "altTitles": [], "url": "/same", "publicUrl": "", "rating": -1.0,
                "contentRating": null, "coverUrl": null, "tags": [], "state": null, "authors": [], "source": source,
            }))
            .unwrap()
        };
        std::fs::create_dir_all(root.join("Same")).unwrap();
        std::fs::write(root.join("Same/index.json"), r#"{"source":"A","url":"/same"}"#).unwrap();
        assert_eq!(manga_dir(&root, &manga("A")), root.join("Same"));
        assert_eq!(manga_dir(&root, &manga("B")), root.join("Same [B]"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn chapters_download_in_the_order_they_were_added() {
        let mut jobs = Jobs::new();
        for id in [30, 10, 20] {
            Queue::add(&mut jobs, &title(), &chapter(id));
        }
        let mut order = Vec::new();
        while let Some((id, job)) = Queue::next(&jobs) {
            order.push(job.chapter.id);
            jobs.get_mut(&id).unwrap().status = Status::Complete;
        }
        assert_eq!(order, [30, 10, 20]);
    }

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustatsu-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn title() -> Manga {
        serde_json::from_value(serde_json::json!({
            "id": 1, "title": "T", "altTitles": [], "url": "/t", "publicUrl": "", "rating": -1.0,
            "contentRating": null, "coverUrl": null, "tags": [], "state": null, "authors": [], "source": "A",
        }))
        .unwrap()
    }

    fn chapter(id: i64) -> MangaChapter {
        serde_json::from_value(serde_json::json!({
            "id": id, "title": null, "number": id as f32, "volume": 0, "url": format!("/t/{id}"),
            "scanlator": null, "uploadDate": 0, "branch": null, "source": "A",
        }))
        .unwrap()
    }

    #[test]
    fn the_queue_survives_a_restart() {
        let dir = test_dir("queue");
        let file = dir.join("download-queue.json");
        let queue = Queue::open(file.clone());
        {
            let mut jobs = queue.jobs().unwrap();
            assert_eq!(Queue::add(&mut jobs, &title(), &chapter(1)), Some(1));
            assert_eq!(Queue::add(&mut jobs, &title(), &chapter(2)), Some(2));
            assert_eq!(
                Queue::add(&mut jobs, &title(), &chapter(2)),
                None,
                "waiting already"
            );
        }
        assert!(
            queue.finish(1, Err(Stop::Failed("gone".into()))).is_none(),
            "one is left"
        );
        // The names are part of the file format and known to the page.
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            (&saved["1"]["status"], &saved["2"]["status"]),
            (&"failed".into(), &"queued".into())
        );

        let queue = Queue::open(file);
        let mut jobs = queue.jobs().unwrap();
        assert_eq!(
            (jobs[&1].status, jobs[&2].status),
            (Status::Failed, Status::Interrupted)
        );
        assert_eq!(jobs[&1].error.as_deref(), Some("gone"));
        assert_eq!(
            Queue::add(&mut jobs, &title(), &chapter(1)),
            Some(3),
            "a new attempt"
        );
        assert!(!jobs.contains_key(&1));
        drop(jobs);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancelled_downloads_are_not_failures() {
        let dir = test_dir("cancel");
        let queue = Queue::open(dir.join("q.json"));
        Queue::add(&mut queue.jobs().unwrap(), &title(), &chapter(1));
        assert!(queue.finish(1, Err(Stop::Cancelled)).is_none());
        let jobs = queue.jobs().unwrap();
        assert_eq!((jobs[&1].status, &jobs[&1].error), (Status::Cancelled, &None));
        drop(jobs);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn archives_hold_the_pages_in_order() {
        let dir = test_dir("archive");
        let mut jobs = Jobs::new();
        for id in [1, 2] {
            Queue::add(&mut jobs, &title(), &chapter(id));
        }
        for job in jobs.values() {
            let files = Files::new(&dir, job);
            std::fs::create_dir_all(&files.pages).unwrap();
            for name in ["1000.jpg", "002.png", "001.jpg"] {
                std::fs::write(files.pages.join(name), name).unwrap();
            }
            write_archive(&files).unwrap();
            add_to_index(&files, &job.manga, &job.chapter).unwrap();
            let zip = zip::ZipArchive::new(std::fs::File::open(&files.archive).unwrap()).unwrap();
            let names: Vec<_> = (0..zip.len())
                .map(|i| zip.name_for_index(i).unwrap().unwrap())
                .collect();
            assert_eq!(names, ["001.jpg", "002.png", "1000.jpg"]);
            assert!(!files.unfinished_archive().exists());
        }
        let index: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("T/index.json")).unwrap()).unwrap();
        assert_eq!(index["source"], "A");
        assert_eq!(index["chapters"]["2"]["file"], "chapter-2.cbz");
        assert_eq!(index["chapters"].as_object().unwrap().len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
