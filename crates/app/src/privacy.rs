//! Reading without a trace, and hiding 18+ titles. Ports of `isIncognitoModeEnabled`,
//! `incognitoModeForNsfw` and `isNsfwContentDisabled`.

use rustatsu_model::Manga;
use rustatsu_storage::Storage;

use crate::notify::is_adult;

pub const INCOGNITO: &str = "incognito";
/// `ENABLED`, `DISABLED` or `ASK` (the default).
pub const INCOGNITO_ADULT: &str = "incognito_nsfw";
/// Hides 18+ sources and titles everywhere but in the library.
pub const NO_ADULT: &str = "no_nsfw";

/// Whether reading this title must leave nothing behind. With `ASK` the reader asks, and then
/// sends no progress.
pub fn is_private(db: &Storage, manga: &Manga) -> rustatsu_storage::Result<bool> {
    let is = |key: &str, value: &str| {
        Ok::<_, rustatsu_storage::Error>(db.app_setting(key)?.as_deref() == Some(value))
    };
    Ok(is(INCOGNITO, "true")? || is_adult(manga) && is(INCOGNITO_ADULT, "ENABLED")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_titles() {
        let db = Storage::open_in_memory().unwrap();
        let manga = |rating: &str| -> Manga {
            serde_json::from_value(serde_json::json!({
                "id": 1, "title": "T", "altTitles": [], "url": "/t", "publicUrl": "", "rating": -1.0,
                "contentRating": rating, "coverUrl": null, "tags": [], "state": null, "authors": [], "source": "TEST",
            }))
            .unwrap()
        };
        let private = |rating| is_private(&db, &manga(rating)).unwrap();
        assert!(!private("ADULT"));
        db.set_app_setting(INCOGNITO_ADULT, Some("ENABLED")).unwrap();
        assert!(private("ADULT") && !private("SAFE"));
        db.set_app_setting(INCOGNITO, Some("true")).unwrap();
        assert!(private("SAFE"));
    }
}
