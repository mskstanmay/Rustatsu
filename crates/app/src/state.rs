//! Application state shared by commands and the image protocol.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use rustatsu_parsers::config::ConfigStore;
use rustatsu_parsers::{MangaParser, ParserContext, registry};
use rustatsu_storage::Storage;

pub struct AppState {
    pub ctx: ParserContext,
    pub storage: Arc<Mutex<Storage>>,
    /// One instance per source, so paginators keep their state between pages.
    parsers: Mutex<HashMap<String, Arc<dyn MangaParser>>>,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&data_dir)?;
        let storage = Arc::new(Mutex::new(Storage::open(data_dir.join("library.db"))?));
        let mut ctx = ParserContext::new(rustatsu_net::HttpClient::new()?);
        ctx.config = Arc::new(DbConfigStore(Arc::clone(&storage)));
        tracing::info!(dir = %data_dir.display(), "data directory");
        Ok(Self {
            ctx,
            storage,
            parsers: Mutex::new(HashMap::new()),
        })
    }

    pub fn parser(&self, source: &str) -> Result<Arc<dyn MangaParser>, String> {
        let mut parsers = self.parsers.lock().map_err(|e| e.to_string())?;
        if let Some(p) = parsers.get(source) {
            return Ok(Arc::clone(p));
        }
        let parser = registry::create(source, self.ctx.clone()).map_err(|e| e.to_string())?;
        parsers.insert(source.to_owned(), Arc::clone(&parser));
        Ok(parser)
    }

    /// Runs `f` with the database. Calls are short, so a blocking mutex is fine.
    pub fn db<T>(&self, f: impl FnOnce(&mut Storage) -> rustatsu_storage::Result<T>) -> Result<T, String> {
        let mut storage = self.storage.lock().map_err(|e| e.to_string())?;
        f(&mut storage).map_err(|e| e.to_string())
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
