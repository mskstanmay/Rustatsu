//! `rustatsu`: a headless client for exercising parsers end to end.
//!
//! ```text
//! rustatsu sources
//! rustatsu list mangadex --query "one piece"
//! rustatsu details mangapill /manga/2/one-piece
//! rustatsu pages mangapill /chapters/2-10001000/one-piece-chapter-1000
//! rustatsu download mangapill /manga/2/one-piece --chapter 1 --out ./out
//! ```
//!
//! `--json` prints machine-readable output with Kotatsu's field names, which the
//! `oracle/` harness produces too, so the two can be diffed.

mod download;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use rustatsu_model::{Manga, MangaChapter, MangaListFilter, SortOrder};
use rustatsu_parsers::util::url::to_relative_url;
use rustatsu_parsers::{MangaParser, ParserContext, registry};
use serde::Serialize;

#[derive(Parser)]
#[command(name = "rustatsu", version, about = "Rustatsu command-line client")]
struct Cli {
    /// Print JSON instead of human-readable output.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List available sources.
    Sources,
    /// Browse or search a source.
    List {
        source: String,
        /// Search query.
        #[arg(short, long)]
        query: Option<String>,
        /// Sort order, e.g. UPDATED, POPULARITY (defaults to the source's default).
        #[arg(long)]
        order: Option<SortOrder>,
        /// Number of items already loaded (for paging).
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// Show a title's details and chapters.
    Details { source: String, manga_url: String },
    /// List the page image URLs of a chapter.
    Pages { source: String, chapter_url: String },
    /// Show the filter values a source offers (tags, states, ...).
    Filters { source: String },
    /// Download chapter images to a folder.
    Download {
        source: String,
        manga_url: String,
        /// 1-based chapter positions in the chapter list, e.g. `1` or `1,2,5`.
        #[arg(short, long, value_delimiter = ',', default_value = "1")]
        chapter: Vec<usize>,
        #[arg(short, long, default_value = "out")]
        out: PathBuf,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let ctx = ParserContext::new(rustatsu_net::HttpClient::new()?);
    let open = |name: &str| {
        registry::create(name, ctx.clone()).with_context(|| "run `rustatsu sources` to list sources")
    };

    match cli.command {
        Command::Sources => {
            let infos: Vec<_> = registry::sources().iter().map(|s| s.info).collect();
            if cli.json {
                return print_json(&infos);
            }
            for s in infos {
                let lang = if s.locale.is_empty() { "multi" } else { s.locale };
                println!("{:<12} {:<20} {:<6} {}", s.name, s.title, lang, s.content_type);
            }
        }
        Command::List {
            source,
            query,
            order,
            offset,
        } => {
            let parser = open(&source)?;
            let order = order.unwrap_or_else(|| parser.default_sort_order());
            let filter = MangaListFilter {
                query,
                ..Default::default()
            };
            let list = parser.get_list(offset, order, &filter).await?;
            if cli.json {
                return print_json(&list);
            }
            for (i, m) in list.iter().enumerate() {
                println!("{:>3}. {}  [{}]", offset + i + 1, m.title, m.url);
            }
        }
        Command::Details { source, manga_url } => {
            let parser = open(&source)?;
            let mut manga = load_details(&parser, &manga_url).await?;
            if cli.json {
                // Raw parser output, comparable with the oracle's.
                return print_json(&manga);
            }
            fill_missing_title(&mut manga);
            print_details(&manga);
        }
        Command::Pages { source, chapter_url } => {
            let parser = open(&source)?;
            let chapter = chapter_stub(&parser, &chapter_url);
            let pages = parser.get_pages(&chapter).await?;
            if cli.json {
                return print_json(&pages);
            }
            for (i, p) in pages.iter().enumerate() {
                println!("{:>3}. {}", i + 1, parser.get_page_url(p).await?);
            }
        }
        Command::Filters { source } => {
            let parser = open(&source)?;
            let options = parser.get_filter_options().await?;
            if cli.json {
                return print_json(&serde_json::json!({
                    "sortOrders": parser.available_sort_orders(),
                    "capabilities": parser.filter_capabilities(),
                    "options": options,
                }));
            }
            println!("Sort orders: {:?}", parser.available_sort_orders());
            println!("{:#?}", parser.filter_capabilities());
            let tags: Vec<_> = options.available_tags.iter().map(|t| t.title.as_str()).collect();
            println!("Tags ({}): {}", tags.len(), tags.join(", "));
            println!("States: {:?}", options.available_states);
            println!("Locales: {:?}", options.available_locales);
        }
        Command::Download {
            source,
            manga_url,
            chapter,
            out,
        } => {
            let parser = open(&source)?;
            let mut manga = load_details(&parser, &manga_url).await?;
            fill_missing_title(&mut manga);
            let chapters = manga.chapters.as_deref().unwrap_or_default();
            if chapters.is_empty() {
                bail!("{} has no chapters", manga.title);
            }
            for index in chapter {
                let Some(ch) = index.checked_sub(1).and_then(|i| chapters.get(i)) else {
                    bail!("chapter {index} out of range (1..={})", chapters.len());
                };
                let dir = download::chapter(&parser, &manga, ch, &out).await?;
                eprintln!("saved {} to {}", ch.display_name(), dir.display());
            }
        }
    }
    Ok(())
}

/// Loads full details for a manga URL (absolute or source-relative).
async fn load_details(parser: &Arc<dyn MangaParser>, url: &str) -> Result<Manga> {
    let relative = to_relative_url(url, &parser.domain());
    let stub = parser.base().manga_stub(&relative);
    Ok(parser.get_details(&stub).await?)
}

/// Like upstream, many parsers keep the title from the listing in `getDetails`, so a
/// title opened by URL has none. Fall back to the URL slug for display and folders.
fn fill_missing_title(manga: &mut Manga) {
    if manga.title.is_empty() {
        manga.title = title_from_url(&manga.url);
    }
}

/// `/manga/5035/sousou-no-frieren` -> `Sousou No Frieren`.
fn title_from_url(url: &str) -> String {
    let slug = url.trim_end_matches('/').rsplit('/').next().unwrap_or(url);
    slug.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(rustatsu_parsers::util::to_title_case)
        .collect::<Vec<_>>()
        .join(" ")
}

fn chapter_stub(parser: &Arc<dyn MangaParser>, url: &str) -> MangaChapter {
    let url = to_relative_url(url, &parser.domain());
    MangaChapter {
        id: parser.base().uid(&url),
        title: None,
        number: 0.0,
        volume: 0,
        url,
        scanlator: None,
        upload_date: 0,
        branch: None,
        source: parser.source().name.to_owned(),
    }
}

fn print_details(m: &Manga) {
    println!("{}", m.title);
    if !m.alt_titles.is_empty() {
        println!(
            "  also: {}",
            m.alt_titles.iter().cloned().collect::<Vec<_>>().join(" / ")
        );
    }
    println!("  url: {}", m.public_url);
    if let Some(state) = m.state {
        println!("  state: {state}");
    }
    if !m.authors.is_empty() {
        println!(
            "  authors: {}",
            m.authors.iter().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    if !m.tags.is_empty() {
        println!(
            "  tags: {}",
            m.tags
                .iter()
                .map(|t| t.title.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if let Some(d) = &m.description {
        println!("\n{d}\n");
    }
    let chapters = m.chapters.as_deref().unwrap_or_default();
    println!("{} chapters:", chapters.len());
    for (i, c) in chapters.iter().enumerate() {
        let branch = c.branch.as_deref().map(|b| format!(" [{b}]")).unwrap_or_default();
        println!("{:>5}. {}{}", i + 1, c.display_name(), branch);
    }
}

fn print_json<T: Serialize + ?Sized>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
