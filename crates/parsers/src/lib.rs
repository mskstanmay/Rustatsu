//! Manga source parsers for Rustatsu: a port of
//! [kotatsu-parsers](https://github.com/KotatsuApp/kotatsu-parsers).
//!
//! - [`MangaParser`]: the source interface (`MangaParser.kt`).
//! - [`ParserContext`]: what the host provides (`MangaLoaderContext.kt`).
//! - [`ParserBase`]: shared parser state/helpers (`AbstractMangaParser.kt`).
//! - [`registry`]: the list of sources (upstream's generated `MangaParserSource`).

pub mod base;
pub mod config;
pub mod context;
pub mod engines;
mod error;
pub mod explore;
pub mod paginator;
mod parser;
pub mod registry;
pub mod sites;
pub mod util;

pub use base::ParserBase;
pub use context::ParserContext;
pub use error::{Error, Result};
pub use parser::{AuthProvider, MangaParser, PageImage};
pub use rustatsu_model as model;
