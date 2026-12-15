//! Per-source settings. Port of `ConfigKey` / `MangaSourceConfig`.

use std::collections::HashMap;
use std::sync::RwLock;

/// A setting a parser exposes to the user (domain mirror, image server, ...).
///
/// The string returned by [`ConfigKey::key`] is the persistence key and matches
/// Kotatsu's, so imported source settings keep working.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigKey {
    /// Mirror domains; the first one is the default.
    Domain(&'static [&'static str]),
    UserAgent(String),
    ShowSuspiciousContent(bool),
    SplitByTranslations(bool),
    /// `(value, label)` pairs; `None` value means "auto".
    PreferredImageServer {
        presets: &'static [(Option<&'static str>, &'static str)],
        default: Option<&'static str>,
    },
}

impl ConfigKey {
    pub fn key(&self) -> &'static str {
        match self {
            Self::Domain(_) => "domain",
            Self::UserAgent(_) => "user_agent",
            Self::ShowSuspiciousContent(_) => "show_suspicious",
            Self::SplitByTranslations(_) => "split_translations",
            Self::PreferredImageServer { .. } => "img_server",
        }
    }

    /// The default value, as stored (booleans as `"true"`/`"false"`).
    pub fn default_value(&self) -> Option<String> {
        match self {
            Self::Domain(presets) => presets.first().map(|d| (*d).to_owned()),
            Self::UserAgent(ua) => Some(ua.clone()),
            Self::ShowSuspiciousContent(b) | Self::SplitByTranslations(b) => Some(b.to_string()),
            Self::PreferredImageServer { default, .. } => default.map(str::to_owned),
        }
    }
}

/// Storage for source settings. The desktop app backs this with its database;
/// tests and the CLI use [`MemoryConfigStore`].
pub trait ConfigStore: Send + Sync {
    fn get(&self, source: &str, key: &str) -> Option<String>;
    fn set(&self, source: &str, key: &str, value: Option<String>);
}

#[derive(Debug, Default)]
pub struct MemoryConfigStore {
    values: RwLock<HashMap<(String, String), String>>,
}

impl ConfigStore for MemoryConfigStore {
    fn get(&self, source: &str, key: &str) -> Option<String> {
        let values = self.values.read().unwrap_or_else(|e| e.into_inner());
        values.get(&(source.to_owned(), key.to_owned())).cloned()
    }

    fn set(&self, source: &str, key: &str, value: Option<String>) {
        let mut values = self.values.write().unwrap_or_else(|e| e.into_inner());
        let k = (source.to_owned(), key.to_owned());
        match value {
            Some(v) => values.insert(k, v),
            None => values.remove(&k),
        };
    }
}

/// A typed view of one source's settings.
pub struct SourceConfig<'a> {
    pub(crate) store: &'a dyn ConfigStore,
    pub(crate) source: &'a str,
}

impl SourceConfig<'_> {
    /// The stored value, or the key's default.
    pub fn get(&self, key: &ConfigKey) -> Option<String> {
        self.store
            .get(self.source, key.key())
            .filter(|v| !v.is_empty())
            .or_else(|| key.default_value())
    }

    pub fn get_bool(&self, key: &ConfigKey) -> bool {
        self.get(key).is_some_and(|v| v == "true")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_defaults() {
        let store = MemoryConfigStore::default();
        let cfg = SourceConfig {
            store: &store,
            source: "X",
        };
        let domain = ConfigKey::Domain(&["a.org", "b.org"]);
        assert_eq!(cfg.get(&domain).as_deref(), Some("a.org"));
        store.set("X", "domain", Some("b.org".into()));
        assert_eq!(cfg.get(&domain).as_deref(), Some("b.org"));
        assert!(!cfg.get_bool(&ConfigKey::SplitByTranslations(false)));
    }
}
