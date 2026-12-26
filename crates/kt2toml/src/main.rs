//! `kt2toml`: turns kotatsu-parsers template subclasses into a TOML source pack.
//!
//! ```text
//! cargo run -p rustatsu-kt2toml -- --parsers ../kotatsu-parsers --engine madara
//! ```
//!
//! A subclass is converted only if its body consists of `override val`s with literal
//! values that the engine understands. Everything else (function overrides, string
//! templates, computed values) is listed at the end of the pack as needing a hand
//! port, with the reason. The converter is deliberately conservative: a skipped
//! source is a to-do, a wrongly converted one is a silent bug.

mod kotlin;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Parser;
use serde::Serialize;

use kotlin::{Value, parse_source_file};

#[derive(Parser)]
#[command(about = "Generate a Rustatsu source pack from kotatsu-parsers sources")]
struct Args {
    /// Path to a kotatsu-parsers checkout.
    #[arg(long, default_value = "../kotatsu-parsers")]
    parsers: PathBuf,
    /// Template engine to convert (`madara`, `mangareader`, `zeistmanga`, `onemanga`, `pizzareader` or `foolslide`).
    #[arg(long, default_value = "madara")]
    engine: String,
    /// Output file (defaults to crates/parsers/sources/<engine>.toml).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Exclude entries whose configured domain appears in this newline-delimited file.
    #[arg(long)]
    exclude_domains: Option<PathBuf>,
}

/// Engine description: base class name and the overridable properties it supports.
struct EngineSpec {
    dir: &'static str,
    base_class: &'static str,
    /// Kotlin property name → (TOML key, expected kind).
    properties: &'static [(&'static str, &'static str, Kind)],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    SortOrders,
    Int,
    Str,
    Bool,
    Locale,
}

const MADARA: EngineSpec = EngineSpec {
    dir: "madara",
    base_class: "MadaraParser",
    properties: &[
        ("availableSortOrders", "sort_orders", Kind::SortOrders),
        ("firstPage", "first_page", Kind::Int),
        ("withoutAjax", "without_ajax", Kind::Bool),
        ("authorSearchSupported", "author_search_supported", Kind::Bool),
        ("tagPrefix", "tag_prefix", Kind::Str),
        ("datePattern", "date_pattern", Kind::Str),
        ("stylePage", "style_page", Kind::Str),
        ("postReq", "post_req", Kind::Bool),
        ("listUrl", "list_url", Kind::Str),
        ("sourceLocale", "source_locale", Kind::Locale),
        ("selectDesc", "select_desc", Kind::Str),
        ("selectGenre", "select_genre", Kind::Str),
        ("selectTestAsync", "select_test_async", Kind::Str),
        ("selectState", "select_state", Kind::Str),
        ("selectAlt", "select_alt", Kind::Str),
        ("selectDate", "select_date", Kind::Str),
        ("selectChapter", "select_chapter", Kind::Str),
        ("selectBodyPage", "select_body_page", Kind::Str),
        ("selectPage", "select_page", Kind::Str),
        ("selectRequiredLogin", "select_required_login", Kind::Str),
        ("postDataReq", "post_data_req", Kind::Str),
    ],
};

const MANGAREADER: EngineSpec = EngineSpec {
    dir: "mangareader",
    base_class: "MangaReaderParser",
    properties: &[
        ("availableSortOrders", "sort_orders", Kind::SortOrders),
        ("listUrl", "list_url", Kind::Str),
        ("datePattern", "date_pattern", Kind::Str),
        ("sourceLocale", "source_locale", Kind::Locale),
        ("selectMangaList", "select_manga_list", Kind::Str),
        ("selectMangaListImg", "select_manga_list_img", Kind::Str),
        ("selectMangaListTitle", "select_manga_list_title", Kind::Str),
        ("selectChapter", "select_chapter", Kind::Str),
        (
            "detailsDescriptionSelector",
            "details_description_selector",
            Kind::Str,
        ),
        ("encodedSrc", "encoded_src", Kind::Bool),
        ("selectScript", "select_script", Kind::Str),
        ("selectPage", "select_page", Kind::Str),
        ("selectTestScript", "select_test_script", Kind::Str),
        ("isNetShieldProtected", "is_net_shield_protected", Kind::Bool),
    ],
};

const ZEISTMANGA: EngineSpec = EngineSpec {
    dir: "zeistmanga",
    base_class: "ZeistMangaParser",
    properties: &[
        ("availableSortOrders", "sort_orders", Kind::SortOrders),
        ("sateOngoing", "state_ongoing", Kind::Str),
        ("sateFinished", "state_finished", Kind::Str),
        ("sateAbandoned", "state_abandoned", Kind::Str),
        ("maxMangaResults", "max_manga_results", Kind::Int),
        ("mangaCategory", "manga_category", Kind::Str),
        ("datePattern", "date_pattern", Kind::Str),
        ("selectTags", "select_tags", Kind::Str),
        ("selectPage", "select_page", Kind::Str),
    ],
};

const ONEMANGA: EngineSpec = EngineSpec {
    dir: "onemanga",
    base_class: "OneMangaParser",
    properties: &[("availableSortOrders", "sort_orders", Kind::SortOrders)],
};

const PIZZAREADER: EngineSpec = EngineSpec {
    dir: "pizzareader",
    base_class: "PizzaReaderParser",
    properties: &[
        ("ongoingFilter", "ongoing_filter", Kind::Str),
        ("completedFilter", "completed_filter", Kind::Str),
        ("hiatusFilter", "hiatus_filter", Kind::Str),
        ("abandonedFilter", "abandoned_filter", Kind::Str),
    ],
};

const FOOLSLIDE: EngineSpec = EngineSpec {
    dir: "foolslide",
    base_class: "FoolSlideParser",
    properties: &[
        ("listUrl", "list_url", Kind::Str),
        ("searchUrl", "search_url", Kind::Str),
        ("pagination", "pagination", Kind::Bool),
        ("datePattern", "date_pattern", Kind::Str),
        ("selectInfo", "select_info", Kind::Str),
        ("selectDate", "select_date", Kind::Str),
        ("selectChapter", "select_chapter", Kind::Str),
    ],
};

#[derive(Serialize)]
struct Pack {
    source: Vec<PackEntry>,
}

/// One `[[source]]` table; ordered so the common fields come first.
#[derive(Debug, Serialize)]
struct PackEntry {
    name: String,
    title: String,
    locale: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content_type: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    broken: bool,
    domains: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    search_page_size: Option<u32>,
    #[serde(flatten)]
    overrides: BTreeMap<String, toml::Value>,
    origin: String,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let spec = match args.engine.as_str() {
        "madara" => MADARA,
        "mangareader" => MANGAREADER,
        "zeistmanga" => ZEISTMANGA,
        "onemanga" => ONEMANGA,
        "pizzareader" => PIZZAREADER,
        "foolslide" => FOOLSLIDE,
        other => bail!(
            "unknown engine {other:?} (supported: madara, mangareader, zeistmanga, onemanga, pizzareader, foolslide)"
        ),
    };
    let site_dir = args
        .parsers
        .join("src/main/kotlin/org/koitharu/kotatsu/parsers/site")
        .join(spec.dir);
    let mut files = Vec::new();
    collect_kt(&site_dir, &mut files).with_context(|| format!("reading {}", site_dir.display()))?;
    files.sort();

    let mut converted = Vec::new();
    let mut skipped: Vec<(String, String)> = Vec::new();
    let excluded_domains: BTreeSet<String> = args
        .exclude_domains
        .as_deref()
        .map(std::fs::read_to_string)
        .transpose()?
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_ascii_lowercase)
        .collect();
    let mut excluded: Vec<(String, String)> = Vec::new();
    for path in files {
        if path.file_stem().and_then(|s| s.to_str()) == Some(spec.base_class) {
            continue;
        }
        let rel = path
            .strip_prefix(site_dir.parent().expect("site dir"))
            .unwrap_or(&path);
        let origin = rel.to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(&path)?;
        match convert(&spec, &text, &origin) {
            Ok(entry) => {
                if let Some(domain) = entry
                    .domains
                    .iter()
                    .find(|domain| excluded_domains.contains(&domain.to_ascii_lowercase()))
                {
                    excluded.push((entry.name, domain.clone()));
                } else {
                    converted.push(entry);
                }
            }
            Err(reason) => skipped.push((origin, reason)),
        }
    }
    converted.sort_by(|a, b| a.name.cmp(&b.name));

    let total = converted.len() + excluded.len() + skipped.len();
    let converted_count = converted.len();
    let mut out = format!(
        "# Generated by kt2toml from kotatsu-parsers site/{}/ — do not edit by hand.\n\
         # {} of {} subclasses converted; {} excluded by the liveness list; the rest need a hand port (listed at the end).\n\n",
        spec.dir,
        converted_count,
        total,
        excluded.len()
    );
    out += &toml::to_string(&Pack { source: converted }).context("serializing pack")?;
    out += "\n# ---- Needs a hand port ----\n";
    for (origin, reason) in &skipped {
        out += &format!("# {origin}: {reason}\n");
    }
    if !excluded.is_empty() {
        out += "\n# ---- Excluded by liveness audit ----\n";
        for (name, domain) in &excluded {
            out += &format!("# {name}: excluded domain {domain}\n");
        }
    }

    let out_path = args
        .out
        .unwrap_or_else(|| PathBuf::from(format!("crates/parsers/sources/{}.toml", spec.dir)));
    std::fs::write(&out_path, out).with_context(|| format!("writing {}", out_path.display()))?;
    eprintln!(
        "{}: converted {} of {total}, skipped {}",
        out_path.display(),
        converted_count,
        skipped.len()
    );
    Ok(())
}

fn collect_kt(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_kt(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "kt") {
            out.push(path);
        }
    }
    Ok(())
}

fn convert(spec: &EngineSpec, text: &str, origin: &str) -> Result<PackEntry, String> {
    let file = parse_source_file(text, spec.base_class)?;
    if spec.dir != "mangareader" && file.search_page_size.is_some() {
        return Err("searchPageSize is unsupported for this engine".into());
    }
    let mut domains = vec![file.domain.clone()];
    let mut overrides = BTreeMap::new();
    for (prop, value) in &file.overrides {
        if prop == "configKeyDomain" {
            match value {
                Value::Domains(list) => domains = list.clone(),
                _ => return Err("configKeyDomain is not a literal ConfigKey.Domain(...)".into()),
            }
            continue;
        }
        if prop == "filterCapabilities" {
            if spec.dir != "mangareader" {
                return Err("filterCapabilities is unsupported for this engine".into());
            }
            let Value::FilterCapabilities(values) = value else {
                return Err("filterCapabilities is not a supported copy expression".into());
            };
            for (name, enabled) in values {
                let key = match name.as_str() {
                    "isMultipleTagsSupported" => "multiple_tags_supported",
                    "isTagsExclusionSupported" => "tags_exclusion_supported",
                    "isSearchSupported" => "search_supported",
                    "isSearchWithFiltersSupported" => "search_with_filters_supported",
                    _ => return Err(format!("unsupported filter capability `{name}`")),
                };
                overrides.insert(key.to_owned(), toml::Value::Boolean(*enabled));
            }
            continue;
        }
        let Some((_, key, kind)) = spec.properties.iter().find(|(p, ..)| p == prop) else {
            return Err(format!("overrides unsupported property `{prop}`"));
        };
        let v = match (kind, value) {
            (Kind::SortOrders, Value::SortOrders(orders)) => {
                toml::Value::Array(orders.iter().cloned().map(toml::Value::String).collect())
            }
            (Kind::Int, Value::Int(n)) => toml::Value::Integer(*n),
            (Kind::Str, Value::Str(s)) => toml::Value::String(s.clone()),
            (Kind::Bool, Value::Bool(b)) => toml::Value::Boolean(*b),
            (Kind::Locale, Value::Locale(l)) => toml::Value::String(l.clone()),
            (kind, v) => return Err(format!("`{prop}` has unexpected value {v:?} (expected {kind:?})")),
        };
        overrides.insert((*key).to_owned(), v);
    }
    Ok(PackEntry {
        name: file.name,
        title: file.title,
        locale: file.locale,
        content_type: file.content_type,
        broken: file.broken,
        domains,
        page_size: file.page_size,
        search_page_size: file.search_page_size,
        overrides,
        origin: origin.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_value_only_subclass() {
        let kt = r#"
package org.koitharu.kotatsu.parsers.site.madara.en

@Broken
@MangaSourceParser("BESTMANHUACOM", "BestManhua.com", "en", ContentType.HENTAI)
internal class BestManhuaCom(context: MangaLoaderContext) :
	MadaraParser(context, MangaParserSource.BESTMANHUACOM, "bestmanhua.com", 10) {
	override val withoutAjax = true
	override val datePattern = "dd/MM/yyyy"
	override val sourceLocale: Locale = Locale.ENGLISH
	override val selectState = "div.a:contains(Status), " +
		"div.b"
}
"#;
        let e = convert(&MADARA, kt, "madara/en/BestManhuaCom.kt").unwrap();
        assert_eq!(e.name, "BESTMANHUACOM");
        assert!(e.broken);
        assert_eq!(e.content_type.as_deref(), Some("HENTAI"));
        assert_eq!(e.page_size, Some(10));
        assert_eq!(e.overrides["without_ajax"], toml::Value::Boolean(true));
        assert_eq!(e.overrides["source_locale"], toml::Value::String("en".into()));
        assert_eq!(
            e.overrides["select_state"],
            toml::Value::String("div.a:contains(Status), div.b".into())
        );
    }

    #[test]
    fn rejects_function_overrides_and_templates() {
        let with_fun = r#"
@MangaSourceParser("X", "X", "en")
internal class X(context: MangaLoaderContext) : MadaraParser(context, MangaParserSource.X, "x.org") {
	override suspend fun getPages(chapter: MangaChapter): List<MangaPage> = TODO()
}"#;
        assert!(convert(&MADARA, with_fun, "x").unwrap_err().contains("getPages"));
        let with_template = r#"
@MangaSourceParser("Y", "Y", "en")
internal class Y(context: MangaLoaderContext) : MadaraParser(context, MangaParserSource.Y, "y.org") {
	override val listUrl = "$domain/manga/"
}"#;
        assert!(convert(&MADARA, with_template, "y").is_err());
    }

    #[test]
    fn converts_mangareader_sizes_and_filter_copy() {
        let kt = r#"
@MangaSourceParser("X", "X", "en")
internal class X(context: MangaLoaderContext) :
    MangaReaderParser(context, MangaParserSource.X, "x.org", searchPageSize = 10, pageSize = 20) {
    override val selectPage = "div#readerarea img"
    override val filterCapabilities: MangaListFilterCapabilities
        get() = super.filterCapabilities.copy(
            isTagsExclusionSupported = false,
            isSearchWithFiltersSupported = true,
        )
}"#;
        let e = convert(&MANGAREADER, kt, "x").unwrap();
        assert_eq!(e.page_size, Some(20));
        assert_eq!(e.search_page_size, Some(10));
        assert_eq!(
            e.overrides["tags_exclusion_supported"],
            toml::Value::Boolean(false)
        );
        assert_eq!(
            e.overrides["search_with_filters_supported"],
            toml::Value::Boolean(true)
        );
        assert!(convert(&MADARA, kt, "x").is_err());
    }
}
