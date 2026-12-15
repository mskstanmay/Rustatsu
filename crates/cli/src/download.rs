//! Chapter download: resolves page URLs and saves the images in order.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use futures::{StreamExt, TryStreamExt};
use rustatsu_model::{Manga, MangaChapter};
use rustatsu_parsers::MangaParser;

const PARALLEL_PAGES: usize = 4;

/// Downloads every page of `chapter` into `<out>/<manga>/<chapter>/NNN.<ext>`.
pub async fn chapter(
    parser: &Arc<dyn MangaParser>,
    manga: &Manga,
    chapter: &MangaChapter,
    out: &Path,
) -> Result<PathBuf> {
    let dir = out
        .join(sanitize(&manga.title))
        .join(sanitize(&chapter.display_name()));
    tokio::fs::create_dir_all(&dir)
        .await
        .with_context(|| format!("creating {}", dir.display()))?;

    let pages = parser.get_pages(chapter).await?;
    let web = parser.web_client();
    let total = pages.len();
    futures::stream::iter(pages.iter().enumerate())
        .map(|(i, page)| {
            let (web, dir) = (web.clone(), dir.clone());
            async move {
                let url = parser.get_page_url(page).await?;
                let response = web
                    .get(&url)
                    .await
                    .with_context(|| format!("page {} ({url})", i + 1))?;
                let ext = extension(response.content_type(), &url);
                let path = dir.join(format!("{:03}.{ext}", i + 1));
                tokio::fs::write(&path, &response.body).await?;
                eprintln!("  [{}/{total}] {}", i + 1, path.display());
                anyhow::Ok(())
            }
        })
        .buffer_unordered(PARALLEL_PAGES)
        .try_collect::<()>()
        .await?;
    Ok(dir)
}

fn extension(content_type: Option<&str>, url: &str) -> &'static str {
    match content_type.map(|c| c.split(';').next().unwrap_or("").trim()) {
        Some("image/jpeg") => "jpg",
        Some("image/png") => "png",
        Some("image/webp") => "webp",
        Some("image/gif") => "gif",
        Some("image/avif") => "avif",
        _ => {
            let path = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
            ["jpg", "jpeg", "png", "webp", "gif", "avif"]
                .into_iter()
                .find(|e| path.ends_with(&format!(".{e}")))
                .unwrap_or("img")
        }
    }
}

/// Makes a string safe as a file name on Windows, macOS and Linux.
fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').to_owned();
    if trimmed.is_empty() {
        "untitled".to_owned()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_and_extensions() {
        assert_eq!(sanitize("Vol 1: Romance Dawn?"), "Vol 1_ Romance Dawn_");
        assert_eq!(sanitize(" .. "), "untitled");
        assert_eq!(extension(Some("image/webp; charset=binary"), "x"), "webp");
        assert_eq!(extension(None, "https://c/a/001.JPG?t=1"), "jpg");
    }
}
