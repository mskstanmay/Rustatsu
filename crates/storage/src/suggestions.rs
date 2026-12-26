//! Suggested titles. Port of `SuggestionDao` and `SuggestionRepository`.

use rusqlite::params;
use rustatsu_model::Manga;

use crate::{Result, Storage, manga_from_row, now_millis};

impl Storage {
    /// Replaces all suggestions. Known titles keep their stored data, because a listing
    /// carries less of it (deviation: upstream overwrites them).
    pub fn replace_suggestions(&mut self, suggestions: &[(Manga, f32)]) -> Result<()> {
        self.transaction(|db| {
            // Titles that were only stored as an earlier suggestion would pile up.
            db.conn.execute(
                "DELETE FROM manga WHERE manga_id IN (SELECT manga_id FROM suggestions)
                    AND manga_id NOT IN (SELECT manga_id FROM history UNION SELECT manga_id FROM favourites
                        UNION SELECT manga_id FROM bookmarks UNION SELECT manga_id FROM stats
                        UNION SELECT manga_id FROM scrobblings)",
                [],
            )?;
            db.conn.execute("DELETE FROM suggestions", [])?;
            for (manga, relevance) in suggestions {
                if db.get_manga(manga.id)?.is_none() {
                    db.upsert_manga(manga)?;
                }
                db.conn.execute(
                    "INSERT OR REPLACE INTO suggestions (manga_id, relevance, created_at) VALUES (?1, ?2, ?3)",
                    params![manga.id, relevance, now_millis()],
                )?;
            }
            Ok(())
        })
    }

    /// Best matches first.
    pub fn suggestions(&self) -> Result<Vec<Manga>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT m.* FROM suggestions s JOIN manga m ON m.manga_id = s.manga_id ORDER BY s.relevance DESC",
        )?;
        let rows = stmt.query_map([], manga_from_row)?;
        let mut out = Vec::new();
        for manga in rows {
            let mut manga = manga?;
            manga.tags = self.tags_of(manga.id)?;
            out.push(manga);
        }
        Ok(out)
    }

    /// Titles most recently added to any category. Port of `getLastManga`.
    pub fn recent_favourites(&self, limit: usize) -> Result<Vec<Manga>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT m.* FROM manga m JOIN favourites f ON f.manga_id = m.manga_id WHERE f.deleted_at = 0
             GROUP BY m.manga_id ORDER BY MAX(f.created_at) DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit as i64], manga_from_row)?;
        let mut out = rows.collect::<Result<Vec<_>, _>>()?;
        for m in &mut out {
            m.tags = self.tags_of(m.id)?;
        }
        Ok(out)
    }

    /// Ids of all titles in the library or in the history.
    pub fn known_titles(&self) -> Result<std::collections::HashSet<i64>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT manga_id FROM history WHERE deleted_at = 0
             UNION SELECT manga_id FROM favourites WHERE deleted_at = 0",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn suggestions_updated_at(&self) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT MAX(created_at) FROM suggestions", [], |r| r.get(0))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::manga;

    #[test]
    fn replaces_and_cleans_up() {
        let mut db = Storage::open_in_memory().unwrap();
        let category = db.create_category("c").unwrap().id;
        db.replace_suggestions(&[(manga(1), 0.2), (manga(2), 0.9), (manga(3), 0.5)])
            .unwrap();
        db.add_favourite(1, category).unwrap();
        let ids = |db: &Storage| -> Vec<_> { db.suggestions().unwrap().into_iter().map(|m| m.id).collect() };
        assert_eq!(ids(&db), [2, 3, 1]);
        let poorer = Manga {
            title: "other".into(),
            ..manga(1)
        };
        db.replace_suggestions(&[(poorer, 1.0)]).unwrap();
        assert_eq!(ids(&db), [1]);
        assert_eq!(db.suggestions().unwrap()[0].title, manga(1).title);
        assert!(db.get_manga(2).unwrap().is_none());
        assert!(db.suggestions_updated_at().unwrap().is_some());
        db.replace_suggestions(&[]).unwrap();
        assert!(db.get_manga(1).unwrap().is_some());
        assert_eq!(db.suggestions_updated_at().unwrap(), None);
    }
}
