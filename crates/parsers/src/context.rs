//! Port of `MangaLoaderContext`: what the host application provides to parsers.

use std::sync::Arc;

use rustatsu_model::Locale;
use rustatsu_net::HttpClient;

use crate::config::{ConfigStore, MemoryConfigStore};

/// Shared services for all parsers.
#[derive(Clone)]
pub struct ParserContext {
    pub http: HttpClient,
    pub config: Arc<dyn ConfigStore>,
    /// User's preferred content languages, most preferred first.
    pub preferred_locales: Vec<Locale>,
    pub default_user_agent: String,
}

impl ParserContext {
    /// A context with in-memory settings and English preference.
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            config: Arc::new(MemoryConfigStore::default()),
            preferred_locales: vec![Locale::new("en")],
            default_user_agent: rustatsu_net::user_agents::DEFAULT.to_owned(),
        }
    }
}
