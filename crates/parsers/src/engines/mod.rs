//! Template engines: one Rust implementation per upstream template parser
//! (`MadaraParser`, `MangaReaderParser`, ...), configured per source by data.
//!
//! Upstream has hundreds of 10–30 line subclasses that only change a domain and a
//! few `override val`s. Here those become entries in a TOML source pack
//! (`sources/<engine>.toml`, generated from the Kotlin sources by `kt2toml`).

pub mod foolslide;
pub mod fuzzydoodle;
pub mod gallery;
pub mod galleryadults;
pub mod gattsu;
pub mod guya;
pub mod liliana;
pub mod madara;
pub mod manga18;
pub mod mangareader;
pub mod onemanga;
pub mod pizzareader;
pub mod wpcomics;
pub mod zeistmanga;

use std::sync::Arc;

use rustatsu_model::{ContentType, SourceInfo};
use serde::Deserialize;

use crate::context::ParserContext;
use crate::parser::MangaParser;
use crate::registry::SourceEntry;

/// One source in a pack: the `@MangaSourceParser` annotation, the constructor's
/// domain(s) and the engine-specific overrides (`C`).
#[derive(Debug, Clone, Deserialize)]
pub struct SourceDef<C> {
    pub name: String,
    pub title: String,
    #[serde(default)]
    pub locale: String,
    #[serde(default)]
    pub content_type: Option<ContentType>,
    #[serde(default)]
    pub broken: bool,
    pub domains: Vec<String>,
    #[serde(flatten)]
    pub config: C,
}

#[derive(Debug, Deserialize)]
struct Pack<C> {
    #[serde(rename = "source", default = "Vec::new")]
    sources: Vec<SourceDef<C>>,
}

/// An engine that can turn source definitions into registry entries.
pub trait Engine: Sized + Send + Sync + 'static {
    type Config: serde::de::DeserializeOwned + Send + Sync + 'static;

    /// Checks a definition (e.g. that its selectors parse).
    fn validate(def: &SourceDef<Self::Config>) -> Result<(), String>;

    fn create(
        ctx: ParserContext,
        source: &'static SourceInfo,
        domains: &'static [&'static str],
        def: Arc<SourceDef<Self::Config>>,
    ) -> Self;
}

/// Validation errors per source name, for diagnostics and tests.
pub fn validate_pack<E: Engine>(toml_text: &str) -> Result<Vec<(String, String)>, String> {
    let pack: Pack<E::Config> = toml::from_str(toml_text).map_err(|e| e.to_string())?;
    Ok(pack
        .sources
        .iter()
        .filter_map(|def| {
            validate_common(def)
                .and_then(|()| E::validate(def))
                .err()
                .map(|e| (def.name.clone(), e))
        })
        .collect())
}

/// Parses a TOML pack into registry entries. Invalid definitions are skipped with a
/// warning rather than failing the whole pack.
pub fn load_pack<E: Engine + MangaParser>(toml_text: &str) -> Result<Vec<SourceEntry>, String> {
    let pack: Pack<E::Config> = toml::from_str(toml_text).map_err(|e| e.to_string())?;
    let mut entries = Vec::with_capacity(pack.sources.len());
    for def in pack.sources {
        if let Err(e) = validate_common(&def).and_then(|()| E::validate(&def)) {
            tracing::warn!(source = %def.name, "skipping source: {e}");
            continue;
        }
        let mut info = SourceInfo::new(leak(&def.name), leak(&def.title), leak(&def.locale));
        if let Some(ct) = def.content_type {
            info = info.content_type(ct);
        }
        if def.broken {
            info = info.broken();
        }
        let info: &'static SourceInfo = Box::leak(Box::new(info));
        let domains = leak_domains(&def.domains);
        let def = Arc::new(def);
        entries.push(SourceEntry {
            info,
            factory: Arc::new(move |ctx| {
                Arc::new(E::create(ctx, info, domains, Arc::clone(&def))) as Arc<dyn MangaParser>
            }),
        });
    }
    Ok(entries)
}

fn validate_common<C>(def: &SourceDef<C>) -> Result<(), String> {
    if def.domains.is_empty() {
        return Err("no domains".into());
    }
    if !def
        .name
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        return Err(format!("invalid source name {:?}", def.name));
    }
    Ok(())
}

/// Source metadata lives for the whole program (like upstream's enum), so the
/// strings loaded from packs are leaked once at startup.
fn leak(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

fn leak_domains(domains: &[String]) -> &'static [&'static str] {
    Box::leak(
        domains
            .iter()
            .map(|d| leak(d))
            .collect::<Vec<_>>()
            .into_boxed_slice(),
    )
}

/// Helpers for the engines' offline tests.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// The parser of one source of a pack; also checks that the whole pack is valid.
    pub fn from_pack<E: Engine>(pack: &str, name: &str) -> E {
        assert_eq!(validate_pack::<E>(pack).unwrap(), []);
        let pack: Pack<E::Config> = toml::from_str(pack).unwrap();
        let def = pack.sources.into_iter().find(|d| d.name == name).unwrap();
        let mut info = SourceInfo::new(leak(&def.name), leak(&def.title), leak(&def.locale));
        if let Some(ct) = def.content_type {
            info = info.content_type(ct);
        }
        E::create(
            crate::sites::testing::ctx(),
            Box::leak(Box::new(info)),
            leak_domains(&def.domains),
            Arc::new(def),
        )
    }
}
