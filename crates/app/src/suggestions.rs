//! Titles the user may like, found by the genres of what they read. Port of `SuggestionsWorker`.

use std::collections::HashSet;

use futures::StreamExt;
use rustatsu_model::{ContentType, Manga, MangaListFilter, MangaTag, SortOrder, SourceInfo};
use rustatsu_parsers::{MangaParser, registry};
use rustatsu_storage::Storage;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::CmdResult;
use crate::ipc::Js;
use crate::notify::{Notification, is_adult};
use crate::state::AppState;

pub const SUGGESTIONS_ENABLED: &str = "suggestions";
pub const SUGGESTIONS_NOTIFY: &str = "suggestions_notifications";
pub const SUGGESTIONS_SKIP_ADULT: &str = "suggestions_exclude_nsfw";
/// Genres separated by commas, like upstream.
pub const SUGGESTIONS_SKIP_TAGS: &str = "suggestions_exclude_tags";

const MAX_RESULTS: usize = 160;
const MAX_PARALLELISM: usize = 3;
const MAX_SOURCE_RESULTS: usize = 20;
const MAX_RAW_RESULTS: usize = 280;
const MAX_SOURCES: usize = MAX_RAW_RESULTS / MAX_SOURCE_RESULTS;
const TAG_EQ_THRESHOLD: f32 = 0.4;
const RATING_MIN: f32 = 0.5;
const PREFERRED_ORDERS: [SortOrder; 4] = [
    SortOrder::Updated,
    SortOrder::Newest,
    SortOrder::Popularity,
    SortOrder::Rating,
];

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = cost.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// Port of `String.almostEquals`.
fn almost_equals(a: &str, b: &str) -> bool {
    let chars = |s: &str| s.to_lowercase().chars().collect::<Vec<_>>();
    let (a, b) = (chars(a), chars(b));
    levenshtein(&a, &b) as f32 / ((a.len() + b.len()) as f32 / 2.0) < TAG_EQ_THRESHOLD
}

/// Port of `takeMostFrequent`.
fn most_frequent(titles: impl Iterator<Item = String>, limit: usize) -> Vec<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for title in titles {
        match counts.iter_mut().find(|(t, _)| *t == title) {
            Some((_, n)) => *n += 1,
            None => counts.push((title, 1)),
        }
    }
    counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    counts.into_iter().take(limit).map(|(t, _)| t).collect()
}

/// Port of `computeRelevance`: how well a title's genres match the user's, best first.
fn relevance(manga: &Manga, tags: &[String]) -> f32 {
    let (all, own) = (tags.len() as f64, manga.tags.len() as f64);
    let max_weight = (all + all + 1.0 - own) * own / 2.0;
    // Deviation: upstream gets "not a number" without genres and nonsense with very many.
    if max_weight <= 0.0 {
        return 0.0;
    }
    let weight: usize = manga
        .tags
        .iter()
        .filter_map(|tag| tags.iter().position(|t| almost_equals(t, &tag.title)))
        .map(|index| tags.len() - index)
        .sum();
    (weight as f64 / max_weight).powi(2).min(1.0) as f32
}

fn is_blocked(blocked: &[String], tag: &MangaTag) -> bool {
    blocked.iter().any(|b| almost_equals(b, &tag.title))
}

struct Plan {
    tags: Vec<String>,
    blocked: Vec<String>,
    skip_adult: bool,
    sources: Vec<&'static SourceInfo>,
    /// Titles the user knows already.
    known: HashSet<i64>,
}

/// Decides what to ask which sources. `None` without anything to go by.
fn plan(db: &Storage) -> rustatsu_storage::Result<Option<Plan>> {
    let mut seed: Vec<Manga> = db.history(20)?.into_iter().map(|(_, m)| m).collect();
    for manga in db.recent_favourites(20)? {
        if !seed.iter().any(|m| m.id == manga.id) {
            seed.push(manga);
        }
    }
    if seed.is_empty() {
        return Ok(None);
    }
    let usage = db.source_usage()?;
    let used: HashSet<&str> = usage
        .iter()
        .map(|(name, ..)| name.as_str())
        .chain(seed.iter().map(|m| m.source.as_str()))
        .collect();
    let skip_adult = db.app_setting(SUGGESTIONS_SKIP_ADULT)?.as_deref() != Some("false")
        || db.app_setting(crate::privacy::NO_ADULT)?.as_deref() == Some("true");
    let switched_off = db.switched_off_sources()?;
    let sources = registry::sources()
        .iter()
        .map(|s| s.info)
        .filter(|s| !switched_off.iter().any(|off| off == s.name));
    Ok(Some(Plan {
        sources: pick_sources(sources, &used, skip_adult),
        tags: most_frequent(
            seed.iter().flat_map(|m| m.tags.iter().map(|t| t.title.clone())),
            10,
        ),
        blocked: db
            .app_setting(SUGGESTIONS_SKIP_TAGS)?
            .unwrap_or_default()
            .split(',')
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect(),
        skip_adult,
        known: db.known_titles()?,
    }))
}

/// Deviation: Kotatsu users switch sources on one by one and it asks those. Here all sources
/// are on, so ask the ones in use, then others in the same languages.
fn pick_sources(
    all: impl Iterator<Item = &'static SourceInfo>,
    used: &HashSet<&str>,
    skip_adult: bool,
) -> Vec<&'static SourceInfo> {
    let is_adult = |s: &SourceInfo| s.content_type == ContentType::Hentai;
    let (mut picked, mut others): (Vec<_>, Vec<_>) = all
        .filter(|s| !(skip_adult && is_adult(s)))
        .partition(|s| used.contains(s.name));
    fastrand::shuffle(&mut picked);
    fastrand::shuffle(&mut others);
    let mut languages: HashSet<&str> = picked.iter().map(|s| s.locale).collect();
    if languages.is_empty() {
        languages.insert("en");
    }
    others.retain(|s| languages.contains(s.locale) && !is_adult(s));
    picked.extend(others);
    picked.truncate(MAX_SOURCES);
    picked
}

/// Port of `getList`: one page of a source, of a genre the user likes if it has one.
async fn from_source(parser: &dyn MangaParser, plan: &Plan) -> Vec<Manga> {
    let orders = parser.available_sort_orders();
    let order = PREFERRED_ORDERS
        .into_iter()
        .find(|o| orders.contains(o))
        .unwrap_or_else(|| parser.default_sort_order());
    let load = async {
        let available = parser.get_filter_options().await?.available_tags;
        let tag = plan.tags.iter().find_map(|title| {
            available
                .iter()
                .find(|t| !is_blocked(&plan.blocked, t) && almost_equals(&t.title, title))
        });
        let filter = MangaListFilter {
            tags: tag.cloned().into_iter().collect(),
            ..Default::default()
        };
        parser.get_list(0, order, &filter).await
    };
    let mut list = match load.await {
        Ok(list) => list,
        Err(e) => {
            tracing::debug!(source = parser.source().name, "suggestions: {e}");
            return Vec::new();
        }
    };
    list.retain(|m| {
        !(plan.skip_adult && is_adult(m))
            && !m.tags.iter().any(|t| is_blocked(&plan.blocked, t))
            // Deviation: upstream may suggest what the user is already reading.
            && !plan.known.contains(&m.id)
    });
    fastrand::shuffle(&mut list);
    list.truncate(MAX_SOURCE_RESULTS);
    list
}

fn rank(titles: Vec<Manga>, tags: &[String]) -> Vec<(Manga, f32)> {
    let mut seen = HashSet::new();
    let mut ranked: Vec<_> = titles
        .into_iter()
        .filter(|m| seen.insert(m.id))
        .take(MAX_RAW_RESULTS)
        .map(|m| {
            let score = relevance(&m, tags);
            (m, score)
        })
        .collect();
    // Upstream sorts the other way round and so keeps the worst matches.
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    ranked.truncate(MAX_RESULTS);
    ranked
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestionsDto {
    enabled: bool,
    updated_at: Option<i64>,
    items: Vec<Manga>,
}

#[tauri::command(async)]
pub fn suggestions(state: State<'_, AppState>) -> CmdResult<Js<SuggestionsDto>> {
    state.db(|db| {
        Ok(Js(SuggestionsDto {
            enabled: db.app_setting(SUGGESTIONS_ENABLED)?.as_deref() == Some("true"),
            updated_at: db.suggestions_updated_at()?,
            items: db.suggestions()?,
        }))
    })
}

/// Looks for new suggestions and returns how many there are. `background` runs may notify.
#[tauri::command]
pub async fn refresh_suggestions(app: AppHandle, background: bool) -> CmdResult<usize> {
    let state = app.state::<AppState>();
    let state = state.inner();
    let Ok(_guard) = state.suggesting.try_lock() else {
        return Err("Already looking for suggestions".into());
    };
    let Some(plan) = state.db(|db| plan(db))? else {
        return Ok(0);
    };
    // Instances of their own: the ones for browsing remember which page comes next.
    let parsers: Vec<_> = plan
        .sources
        .iter()
        .filter_map(|s| registry::create(s.name, state.ctx.clone()).ok())
        .collect();
    let plan = &plan;
    let searches: Vec<_> = parsers
        .into_iter()
        .map(|parser| async move { from_source(parser.as_ref(), plan).await })
        .collect();
    let lists: Vec<Vec<Manga>> = futures::stream::iter(searches)
        .buffer_unordered(MAX_PARALLELISM)
        .collect()
        .await;
    let ranked = rank(lists.into_iter().flatten().collect(), &plan.tags);
    if ranked.is_empty() {
        // Deviation: without a connection the previous suggestions stay.
        return Err("No source had anything to suggest. Try again later".into());
    }
    state.db(|db| db.replace_suggestions(&ranked))?;
    tracing::info!(count = ranked.len(), "suggestions");
    if background && state.db(|db| db.app_setting(SUGGESTIONS_NOTIFY))?.as_deref() == Some("true") {
        notify(&app, state, plan, &ranked).await;
    }
    Ok(ranked.len())
}

/// Announces one good match that has chapters.
async fn notify(app: &AppHandle, state: &AppState, plan: &Plan, ranked: &[(Manga, f32)]) {
    for _ in 0..4 {
        let (manga, _) = &ranked[fastrand::usize(0..ranked.len().div_ceil(3))];
        let Ok(parser) = state.parser(&manga.source) else {
            continue;
        };
        let Ok(details) = parser.get_details(manga).await else {
            continue;
        };
        if details.chapters.as_ref().is_none_or(Vec::is_empty)
            || (details.rating > 0.0 && details.rating < RATING_MIN)
            || (plan.skip_adult && is_adult(&details))
            || details.tags.iter().any(|t| is_blocked(&plan.blocked, t))
        {
            continue;
        }
        let tags: Vec<_> = details.tags.iter().map(|t| t.title.as_str()).collect();
        let notification = Notification {
            title: format!("You may like {}", details.title),
            body: tags.join(", "),
            route: format!("#/manga/{}", details.id),
        };
        crate::notify::show(app, notification);
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manga(id: i64, tags: &[&str]) -> Manga {
        let tags: Vec<_> = tags
            .iter()
            .map(|t| serde_json::json!({ "title": t, "key": t, "source": "TEST" }))
            .collect();
        serde_json::from_value(serde_json::json!({
            "id": id, "title": format!("T{id}"), "altTitles": [], "url": "/t", "publicUrl": "", "rating": -1.0,
            "contentRating": null, "coverUrl": null, "tags": tags, "state": null, "authors": [], "source": "TEST",
        }))
        .unwrap()
    }

    #[test]
    fn similar_genres_match() {
        assert!(almost_equals("Sci-Fi", "sci fi"));
        assert!(almost_equals("Romance", "romance"));
        assert!(!almost_equals("Horror", "Sports"));
        let empty: Vec<char> = Vec::new();
        assert_eq!(levenshtein(&empty, &['a', 'b']), 2);
        assert_eq!(
            levenshtein(
                &"kitten".chars().collect::<Vec<_>>(),
                &"sitting".chars().collect::<Vec<_>>()
            ),
            3
        );
    }

    #[test]
    fn best_matches_come_first() {
        let tags = most_frequent(
            ["Action", "Drama", "Action", "Romance", "Drama", "Action"]
                .into_iter()
                .map(str::to_owned),
            2,
        );
        assert_eq!(tags, ["Action", "Drama"]);
        assert_eq!(relevance(&manga(1, &["Action", "Drama"]), &tags), 1.0);
        assert_eq!(relevance(&manga(1, &[]), &tags), 0.0);
        let many: Vec<String> = (0..9).map(|n| format!("{n}{n}{n}{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(relevance(&manga(1, &many), &tags), 0.0);

        let ranked = rank(
            vec![
                manga(1, &["Sports"]),
                manga(2, &["Drama"]),
                manga(3, &["Action"]),
                manga(3, &["Action"]),
            ],
            &tags,
        );
        let ids: Vec<_> = ranked.iter().map(|(m, _)| m.id).collect();
        assert_eq!(ids, [3, 2, 1]);
    }

    #[test]
    fn asks_sources_in_use_first() {
        let all = || registry::sources().iter().map(|s| s.info);
        let used = HashSet::from(["MANGAPILL"]);
        let picked = pick_sources(all(), &used, true);
        assert_eq!(picked[0].name, "MANGAPILL");
        assert_eq!(picked.len(), MAX_SOURCES);
        assert!(
            picked
                .iter()
                .all(|s| s.locale == "en" && s.content_type != ContentType::Hentai)
        );
        assert!(!pick_sources(all(), &HashSet::new(), true).is_empty());
    }
}
