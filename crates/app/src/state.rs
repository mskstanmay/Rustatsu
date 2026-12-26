//! Application state shared by commands and the image protocol.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use rustatsu_parsers::config::ConfigStore;
use rustatsu_parsers::{MangaParser, ParserContext, registry};
use rustatsu_storage::Storage;

use crate::commands::CmdResult;
use crate::local::{LocalTitle, Roots};

pub struct AppState {
    pub ctx: ParserContext,
    pub storage: Arc<Mutex<Storage>>,
    pub data_dir: PathBuf,
    pub image_cache_dir: PathBuf,
    pub default_downloads_dir: PathBuf,
    pub local_cache: crate::local::Cache,
    pub image_proxy: crate::network::ImageProxy,
    pub mirrors: rustatsu_parsers::explore::MirrorSwitcher,
    /// Proxy the browser windows were started with. They share one profile, which cannot
    /// change it while a window is open.
    pub browser_proxy: Option<url::Url>,
    /// Browser profile shared by all windows. Android has only one and chooses its place itself.
    #[cfg_attr(mobile, allow(dead_code))]
    pub webview_dir: PathBuf,
    pub downloads: Arc<crate::downloads::Queue>,
    pub trackers: crate::scrobbling::Trackers,
    pub stats: crate::stats::Collector,
    pub presence: crate::presence::Presence,
    pub lock: crate::lock::Lock,
    pub updater: crate::update::Updater,
    /// Held while a sync or a search for suggestions runs.
    pub syncing: tokio::sync::Mutex<()>,
    pub suggesting: tokio::sync::Mutex<()>,
    /// One instance per source, so paginators keep their state between pages.
    parsers: Mutex<HashMap<String, Arc<dyn MangaParser>>>,
}

impl AppState {
    pub fn new(data_dir: PathBuf, webview_dir: PathBuf) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&data_dir)?;
        let image_cache_dir = data_dir.join("image-cache");
        std::fs::create_dir_all(&image_cache_dir)?;
        let downloads_dir = data_dir.join("downloads");
        std::fs::create_dir_all(&downloads_dir)?;
        let downloads = crate::downloads::Queue::open(data_dir.join("download-queue.json"));
        let mut storage = Storage::open(data_dir.join("library.db"))?;
        match storage.repair_rounded_ids() {
            Ok(0) => {}
            Ok(n) => tracing::info!("restored the exact ids of {n} titles"),
            Err(e) => tracing::warn!("repairing title ids: {e}"),
        }
        let lock = crate::lock::Lock::at_launch(&storage)?;
        let storage = Arc::new(Mutex::new(storage));
        let mut ctx = ParserContext::new(rustatsu_net::HttpClient::new_persistent(
            data_dir.join("cookies.json"),
        )?);
        ctx.config = Arc::new(DbConfigStore(Arc::clone(&storage)));
        let network = {
            let storage = storage.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            crate::network::stored_config(&storage)?
        };
        if let Err(e) = crate::network::apply(&ctx.http, &network) {
            tracing::error!("network settings: {e}");
        }
        let browser_proxy = network
            .proxy
            .as_ref()
            .and_then(|p| url::Url::parse(&p.browser_address().ok()?).ok());
        tracing::info!(dir = %data_dir.display(), "data directory");
        Ok(Self {
            trackers: crate::scrobbling::Trackers::new(&storage),
            stats: Default::default(),
            presence: crate::presence::Presence::new(),
            lock,
            updater: Default::default(),
            syncing: Default::default(),
            suggesting: Default::default(),
            ctx,
            storage,
            image_cache_dir,
            default_downloads_dir: downloads_dir,
            data_dir,
            local_cache: Default::default(),
            image_proxy: Default::default(),
            mirrors: Default::default(),
            browser_proxy,
            webview_dir,
            downloads: Arc::new(downloads),
            parsers: Mutex::new(HashMap::new()),
        })
    }

    pub fn parser(&self, source: &str) -> CmdResult<Arc<dyn MangaParser>> {
        let mut parsers = self.parsers.lock().map_err(|e| e.to_string())?;
        if let Some(p) = parsers.get(source) {
            return Ok(Arc::clone(p));
        }
        let parser = registry::create(source, self.ctx.clone()).map_err(|e| e.to_string())?;
        parsers.insert(source.to_owned(), Arc::clone(&parser));
        Ok(parser)
    }

    /// Folders with downloads and other comics on this computer.
    pub fn roots(&self) -> CmdResult<Roots> {
        let (downloads, others) = self.db(|db| {
            Ok((
                db.app_setting(crate::local::DOWNLOADS_DIR)?,
                db.app_setting(crate::local::LOCAL_DIRS)?,
            ))
        })?;
        let mut others: Vec<PathBuf> = others
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        let downloads = match downloads {
            // What was downloaded before the folder was changed stays readable.
            Some(dir) if !dir.is_empty() => {
                others.push(self.default_downloads_dir.clone());
                dir.into()
            }
            _ => self.default_downloads_dir.clone(),
        };
        Ok(Roots { downloads, others })
    }

    pub fn local_titles(&self) -> CmdResult<Vec<LocalTitle>> {
        Ok(crate::local::titles(&self.roots()?, &self.local_cache))
    }

    /// Whether a setting that is off by default was switched on.
    pub fn is_on(&self, key: &str) -> CmdResult<bool> {
        Ok(self.db(|db| db.app_setting(key))?.as_deref() == Some("true"))
    }

    /// Runs `f` with the database. Calls are short, so a blocking mutex is fine.
    pub fn db<T>(&self, f: impl FnOnce(&mut Storage) -> rustatsu_storage::Result<T>) -> CmdResult<T> {
        let mut storage = self.storage.lock().map_err(|e| e.to_string())?;
        f(&mut storage).map_err(|e| e.to_string().into())
    }
}

/// Source settings (domain mirror, image server, ...) persisted in the library DB.
struct DbConfigStore(Arc<Mutex<Storage>>);

impl ConfigStore for DbConfigStore {
    fn get(&self, source: &str, key: &str) -> Option<String> {
        self.0.lock().ok()?.source_setting(source, key).ok().flatten()
    }

    fn set(&self, source: &str, key: &str, value: Option<String>) {
        if let Ok(storage) = self.0.lock()
            && let Err(e) = storage.set_source_setting(source, key, value.as_deref())
        {
            tracing::warn!("saving setting {source}.{key}: {e}");
        }
    }
}
