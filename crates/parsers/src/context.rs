//! Port of `MangaLoaderContext`: what the host application provides to parsers.

use std::sync::Arc;

use async_trait::async_trait;
use rustatsu_model::Locale;
use rustatsu_net::HttpClient;

use crate::config::{ConfigStore, MemoryConfigStore};
use crate::{Error, Result};

/// Runs JavaScript for the few sources that need it (`evaluateJs` upstream).
/// The desktop app implements this with its webview.
#[async_trait]
pub trait JsEvaluator: Send + Sync {
    async fn evaluate(&self, base_url: &str, script: &str) -> Result<Option<String>>;
}

/// Shared services for all parsers.
#[derive(Clone)]
pub struct ParserContext {
    pub http: HttpClient,
    pub config: Arc<dyn ConfigStore>,
    /// User's preferred content languages, most preferred first.
    pub preferred_locales: Vec<Locale>,
    pub default_user_agent: String,
    pub js: Option<Arc<dyn JsEvaluator>>,
}

impl ParserContext {
    /// A context with in-memory settings, English preference and no JS engine.
    pub fn new(http: HttpClient) -> Self {
        Self {
            http,
            config: Arc::new(MemoryConfigStore::default()),
            preferred_locales: vec![Locale::new("en")],
            default_user_agent: rustatsu_net::user_agents::DEFAULT.to_owned(),
            js: None,
        }
    }

    pub async fn evaluate_js(&self, base_url: &str, script: &str) -> Result<Option<String>> {
        match &self.js {
            Some(js) => js.evaluate(base_url, script).await,
            None => Err(Error::Unsupported(
                "JavaScript evaluation is not available".into(),
            )),
        }
    }
}
