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

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use futures::{StreamExt, stream};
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
    Sources {
        /// Include sources disabled in `sources/disabled-sources.txt`.
        #[arg(long)]
        all: bool,
    },
    /// Check each unique source domain with a normal HTTP GET; does not solve browser challenges.
    CheckSites,
    /// Try a source's normal list parser for every name in a newline-delimited file.
    CheckLists {
        source_file: PathBuf,
        /// Maximum number of concurrent parser requests.
        #[arg(long, default_value_t = 12)]
        concurrency: usize,
        /// Per-source deadline in seconds.
        #[arg(long, default_value_t = 15)]
        timeout: u64,
    },
    /// Exercise list, details and page parsing for a newline-delimited source list.
    CheckReading {
        source_file: PathBuf,
        /// Maximum number of sources checked at once.
        #[arg(long, default_value_t = 4)]
        concurrency: usize,
        /// Per-request deadline in seconds.
        #[arg(long, default_value_t = 12)]
        timeout: u64,
    },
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
        /// A whole filter as JSON, e.g. '{"states":["ONGOING"]}'; `--query` is added to it.
        #[arg(long)]
        filter: Option<String>,
    },
    /// Show a title's details and chapters.
    Details { source: String, manga_url: String },
    /// Open a title by the web address of its page.
    Link { url: url::Url },
    /// List titles related to one.
    Related { source: String, manga_url: String },
    /// List the page image URLs of a chapter.
    Pages { source: String, chapter_url: String },
    /// Show the filter values a source offers (tags, states, ...).
    Filters { source: String },
    /// Save one page image as the reader shows it, as PNG.
    Image {
        source: String,
        url: String,
        out: PathBuf,
    },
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
        Command::Sources { all } => {
            let entries = if all {
                registry::all_sources()
            } else {
                registry::sources()
            };
            let infos: Vec<_> = entries.iter().map(|s| s.info).collect();
            if cli.json {
                return print_json(&infos);
            }
            for s in infos {
                let lang = if s.locale.is_empty() { "multi" } else { s.locale };
                println!("{:<12} {:<20} {:<6} {}", s.name, s.title, lang, s.content_type);
            }
        }
        Command::CheckSites => check_sites(ctx, cli.json).await?,
        Command::CheckLists {
            source_file,
            concurrency,
            timeout,
        } => check_lists(ctx, cli.json, source_file, concurrency, timeout).await?,
        Command::CheckReading {
            source_file,
            concurrency,
            timeout,
        } => check_reading(ctx, cli.json, source_file, concurrency, timeout).await?,
        Command::List {
            source,
            query,
            order,
            offset,
            filter,
        } => {
            let parser = open(&source)?;
            let order = order.unwrap_or_else(|| parser.default_sort_order());
            let mut filter: MangaListFilter = match filter {
                Some(json) => serde_json::from_str(&json).context("reading --filter")?,
                None => MangaListFilter::default(),
            };
            filter.query = query.or(filter.query);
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
        Command::Link { url } => {
            let entry = rustatsu_parsers::explore::source_of_link(&ctx, &url)
                .ok_or_else(|| anyhow::anyhow!("no source for {url}"))?;
            let parser = open(entry.info.name)?;
            let manga = rustatsu_parsers::explore::resolve_link(parser.as_ref(), &url).await?;
            if cli.json {
                return print_json(&manga);
            }
            print_details(&manga);
        }
        Command::Related { source, manga_url } => {
            let parser = open(&source)?;
            let mut manga = load_details(&parser, &manga_url).await?;
            fill_missing_title(&mut manga);
            let list = parser.get_related(&manga).await?;
            if cli.json {
                return print_json(&list);
            }
            for m in &list {
                println!("{}  {}", m.url, m.title);
            }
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
        Command::Image { source, url, out } => {
            let page = open(&source)?.load_image(&url).await?;
            image::load_from_memory(&page.bytes)
                .context("reading the image")?
                .into_rgb8()
                .save_with_format(&out, image::ImageFormat::Png)?;
            print_json(&serde_json::json!({ "saved": true }))?;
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SiteCheck {
    domain: String,
    sources: Vec<String>,
    status: String,
    detail: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListCheck {
    source: String,
    title: String,
    locale: String,
    status: String,
    manga_count: Option<usize>,
    detail: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReadingCheck {
    source: String,
    title: String,
    locale: String,
    status: String,
    listing_count: usize,
    detail_title: Option<String>,
    manga_url: Option<String>,
    chapter_url: Option<String>,
    chapter_count: Option<usize>,
    page_count: Option<usize>,
    detail: Option<String>,
}

async fn check_reading(
    ctx: ParserContext,
    json: bool,
    source_file: PathBuf,
    concurrency: usize,
    timeout_secs: u64,
) -> Result<()> {
    let names: std::collections::BTreeSet<String> = std::fs::read_to_string(&source_file)
        .with_context(|| format!("reading source list {}", source_file.display()))?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let jobs = names.into_iter().map(|name| {
        let ctx = ctx.clone();
        async move {
            let Some(entry) = registry::find(&name) else {
                return ReadingCheck {
                    source: name.clone(),
                    title: String::new(),
                    locale: String::new(),
                    status: "unknown_source".to_owned(),
                    listing_count: 0,
                    detail_title: None,
                    manga_url: None,
                    chapter_url: None,
                    chapter_count: None,
                    page_count: None,
                    detail: Some("source is not in the current registry".to_owned()),
                };
            };
            let parser = (entry.factory)(ctx);
            let info = entry.info;
            let deadline = Duration::from_secs(timeout_secs);
            let listing = tokio::time::timeout(
                deadline,
                parser.get_list(0, parser.default_sort_order(), &MangaListFilter::default()),
            )
            .await;
            let items = match listing {
                Ok(Ok(items)) if !items.is_empty() => items,
                Ok(Ok(_)) => {
                    return ReadingCheck {
                        source: info.name.to_owned(),
                        title: info.title.to_owned(),
                        locale: info.locale.to_owned(),
                        status: "empty".to_owned(),
                        listing_count: 0,
                        detail_title: None,
                        manga_url: None,
                        chapter_url: None,
                        chapter_count: None,
                        page_count: None,
                        detail: None,
                    };
                }
                Ok(Err(error)) => {
                    return ReadingCheck {
                        source: info.name.to_owned(),
                        title: info.title.to_owned(),
                        locale: info.locale.to_owned(),
                        status: "list_error".to_owned(),
                        listing_count: 0,
                        detail_title: None,
                        manga_url: None,
                        chapter_url: None,
                        chapter_count: None,
                        page_count: None,
                        detail: Some(error.to_string()),
                    };
                }
                Err(_) => {
                    return ReadingCheck {
                        source: info.name.to_owned(),
                        title: info.title.to_owned(),
                        locale: info.locale.to_owned(),
                        status: "list_timeout".to_owned(),
                        listing_count: 0,
                        detail_title: None,
                        manga_url: None,
                        chapter_url: None,
                        chapter_count: None,
                        page_count: None,
                        detail: Some(format!("source exceeded {timeout_secs} seconds")),
                    };
                }
            };
            let listing_count = items.len();
            let mut last_detail = None;
            for stub in items.iter().take(3) {
                let manga = match tokio::time::timeout(deadline, parser.get_details(stub)).await {
                    Ok(Ok(manga)) => manga,
                    Ok(Err(error)) => {
                        last_detail = Some(error.to_string());
                        continue;
                    }
                    Err(_) => {
                        last_detail = Some(format!("details exceeded {timeout_secs} seconds"));
                        continue;
                    }
                };
                let chapters = manga.chapters.as_deref().unwrap_or_default();
                if chapters.is_empty() {
                    last_detail = Some(format!("{} returned no chapters", manga.title));
                    continue;
                }
                for chapter in chapters.iter().take(2) {
                    match tokio::time::timeout(deadline, parser.get_pages(chapter)).await {
                        Ok(Ok(pages)) if !pages.is_empty() => {
                            return ReadingCheck {
                                source: info.name.to_owned(),
                                title: info.title.to_owned(),
                                locale: info.locale.to_owned(),
                                status: "readable".to_owned(),
                                listing_count,
                                detail_title: Some(manga.title.clone()),
                                manga_url: Some(stub.url.clone()),
                                chapter_url: Some(chapter.url.clone()),
                                chapter_count: Some(chapters.len()),
                                page_count: Some(pages.len()),
                                detail: None,
                            };
                        }
                        Ok(Ok(_)) => {
                            last_detail = Some(format!("{} returned no pages", chapter.display_name()))
                        }
                        Ok(Err(error)) => last_detail = Some(error.to_string()),
                        Err(_) => last_detail = Some(format!("pages exceeded {timeout_secs} seconds")),
                    }
                }
            }
            ReadingCheck {
                source: info.name.to_owned(),
                title: info.title.to_owned(),
                locale: info.locale.to_owned(),
                status: if last_detail
                    .as_deref()
                    .is_some_and(|s| s.contains("returned no chapters"))
                {
                    "no_readable_chapter"
                } else {
                    "details_or_pages_error"
                }
                .to_owned(),
                listing_count,
                detail_title: None,
                manga_url: None,
                chapter_url: None,
                chapter_count: None,
                page_count: None,
                detail: last_detail,
            }
        }
    });
    let mut checks: Vec<ReadingCheck> = stream::iter(jobs)
        .buffer_unordered(concurrency.max(1))
        .collect()
        .await;
    checks.sort_by(|a, b| a.source.cmp(&b.source));
    if json {
        return print_json(&checks);
    }
    for check in &checks {
        println!(
            "{:<24} {:<20} {:<6} {}",
            check.status,
            check.source,
            check.locale,
            check.detail.as_deref().unwrap_or_default()
        );
    }
    let mut counts = BTreeMap::<&str, usize>::new();
    for check in &checks {
        *counts.entry(&check.status).or_default() += 1;
    }
    eprintln!(
        "Checked {} sources through list/details/pages; {counts:?}",
        checks.len()
    );
    Ok(())
}

async fn check_lists(
    ctx: ParserContext,
    json: bool,
    source_file: PathBuf,
    concurrency: usize,
    timeout_secs: u64,
) -> Result<()> {
    let names: std::collections::BTreeSet<String> = std::fs::read_to_string(&source_file)
        .with_context(|| format!("reading source list {}", source_file.display()))?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let jobs = names.into_iter().map(|name| {
        let ctx = ctx.clone();
        async move {
            let Some(entry) = registry::find(&name) else {
                return ListCheck {
                    source: name.clone(),
                    title: String::new(),
                    locale: String::new(),
                    status: "unknown_source".to_owned(),
                    manga_count: None,
                    detail: Some("source is not in the current registry".to_owned()),
                };
            };
            let parser = (entry.factory)(ctx);
            let info = entry.info;
            let result = tokio::time::timeout(
                Duration::from_secs(timeout_secs),
                parser.get_list(0, parser.default_sort_order(), &MangaListFilter::default()),
            )
            .await;
            let (status, manga_count, detail) = match result {
                Ok(Ok(items)) if items.is_empty() => ("empty", Some(0), None),
                Ok(Ok(items)) => ("listed", Some(items.len()), None),
                Ok(Err(error)) => ("error", None, Some(error.to_string())),
                Err(_) => (
                    "timeout",
                    None,
                    Some(format!("source exceeded {timeout_secs} seconds")),
                ),
            };
            ListCheck {
                source: info.name.to_owned(),
                title: info.title.to_owned(),
                locale: info.locale.to_owned(),
                status: status.to_owned(),
                manga_count,
                detail,
            }
        }
    });
    let mut checks: Vec<ListCheck> = stream::iter(jobs)
        .buffer_unordered(concurrency.max(1))
        .collect()
        .await;
    checks.sort_by(|a, b| a.source.cmp(&b.source));

    if json {
        return print_json(&checks);
    }
    for check in &checks {
        println!(
            "{:<16} {:<20} {:<6} {:>4} {}",
            check.status,
            check.source,
            check.locale,
            check.manga_count.unwrap_or_default(),
            check.detail.as_deref().unwrap_or_default()
        );
    }
    let mut counts = BTreeMap::<&str, usize>::new();
    for check in &checks {
        *counts.entry(&check.status).or_default() += 1;
    }
    eprintln!("Checked {} sources; {counts:?}", checks.len());
    Ok(())
}

async fn check_sites(ctx: ParserContext, json: bool) -> Result<()> {
    let mut source_domains = BTreeMap::<String, Vec<String>>::new();
    for entry in registry::sources() {
        let parser = (entry.factory)(ctx.clone());
        let mirrors = parser
            .config_keys()
            .into_iter()
            .find_map(|key| match key {
                rustatsu_parsers::config::ConfigKey::Domain(values) => Some(values),
                _ => None,
            })
            .map(|values| values.iter().map(|d| (*d).to_owned()).collect::<Vec<_>>())
            .unwrap_or_else(|| vec![parser.domain()]);
        source_domains.insert(entry.info.name.to_owned(), mirrors);
    }

    let mut domain_sources = BTreeMap::<String, Vec<String>>::new();
    for (source, domains) in &source_domains {
        for domain in domains {
            domain_sources
                .entry(domain.clone())
                .or_default()
                .push(source.clone());
        }
    }

    let checks: Vec<SiteCheck> = stream::iter(domain_sources.into_iter().map(|(domain, sources)| {
        let ctx = ctx.clone();
        async move {
            let url = format!("https://{domain}/");
            let result = tokio::time::timeout(
                Duration::from_secs(8),
                ctx.http
                    .inner()
                    .get(&url)
                    .header(reqwest::header::USER_AGENT, &ctx.default_user_agent)
                    .send(),
            )
            .await;
            let (status, detail) = match result {
                Ok(Ok(response)) => {
                    let code = response.status().as_u16();
                    let server = response
                        .headers()
                        .get(reqwest::header::SERVER)
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let status = if (code == 403 || code == 429 || code == 503)
                        && (server.contains("cloudflare") || server.contains("challenge"))
                    {
                        "reachable_blocked"
                    } else if response.status().is_success() || response.status().is_redirection() {
                        "live"
                    } else {
                        "reachable_http_error"
                    };
                    (status.to_owned(), Some(code.to_string()))
                }
                Ok(Err(error)) => {
                    let message = format!("{error:?}");
                    let lower = message.to_ascii_lowercase();
                    let status = if error.is_timeout() {
                        "timeout"
                    } else if error.is_connect() && lower.contains("dns") {
                        "dns_error"
                    } else if error.is_connect() && lower.contains("certificate") {
                        "tls_error"
                    } else {
                        "unreachable_or_error"
                    };
                    (status.to_owned(), Some(message))
                }
                Err(_) => ("timeout".to_owned(), Some("request exceeded 8 seconds".into())),
            };
            SiteCheck {
                domain,
                sources,
                status,
                detail,
            }
        }
    }))
    .buffer_unordered(32)
    .collect()
    .await;

    if json {
        return print_json(&checks);
    }
    for check in &checks {
        println!(
            "{:<24} {:<22} {:<6} {}",
            check.status,
            check.domain,
            check.sources.len(),
            check.detail.as_deref().unwrap_or("")
        );
    }
    let mut counts = BTreeMap::<&str, usize>::new();
    for check in &checks {
        *counts.entry(&check.status).or_default() += 1;
    }
    eprintln!("Checked {} unique domains; {counts:?}", checks.len());
    eprintln!("Source count: {}", source_domains.len());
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
