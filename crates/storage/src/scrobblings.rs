//! Links between titles and entries on tracking services. Port of `ScrobblingDao`.

use rusqlite::{Row, params};
use serde::{Deserialize, Serialize};

use crate::{Result, Storage};

/// Port of `ScrobblingEntity`. Serialized like its backup record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scrobbling {
    /// Service number (`ScrobblerService.id`).
    pub scrobbler: i32,
    /// List entry on the service; MyAnimeList has none and uses the title's id.
    pub id: i64,
    pub manga_id: i64,
    /// The title's id on the service.
    pub target_id: i64,
    /// In the service's own words.
    pub status: Option<String>,
    pub chapter: i32,
    pub comment: Option<String>,
    /// `0.0..=1.0`
    pub rating: f32,
}

fn from_row(r: &Row<'_>) -> rusqlite::Result<Scrobbling> {
    Ok(Scrobbling {
        scrobbler: r.get("scrobbler")?,
        id: r.get("id")?,
        manga_id: r.get("manga_id")?,
        target_id: r.get("target_id")?,
        status: r.get("status")?,
        chapter: r.get("chapter")?,
        comment: r.get("comment")?,
        rating: r.get("rating")?,
    })
}

impl Storage {
    /// Deviation: replaces the title's link to that service. Upstream has the list entry in
    /// the key, so linking a title again leaves a second row that is never cleaned up.
    pub fn upsert_scrobbling(&self, s: &Scrobbling) -> Result<()> {
        self.delete_scrobbling(s.scrobbler, s.manga_id)?;
        self.conn.execute(
            "INSERT INTO scrobblings (scrobbler, id, manga_id, target_id, status, chapter, comment, rating)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                s.scrobbler,
                s.id,
                s.manga_id,
                s.target_id,
                s.status,
                s.chapter,
                s.comment,
                s.rating
            ],
        )?;
        Ok(())
    }

    /// Links of one title or, with `None`, of all titles.
    pub fn scrobblings(&self, manga_id: Option<i64>) -> Result<Vec<Scrobbling>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT * FROM scrobblings WHERE ?1 IS NULL OR manga_id = ?1 ORDER BY scrobbler, manga_id",
        )?;
        let rows = stmt.query_map([manga_id], from_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_scrobbling(&self, scrobbler: i32, manga_id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM scrobblings WHERE scrobbler = ?1 AND manga_id = ?2",
            params![scrobbler, manga_id],
        )?;
        Ok(())
    }

    /// Hands the tracker links and reading time of a title over to the one replacing it.
    /// Deviation: upstream moves only the links, so the time read so far disappears.
    pub fn move_records(&self, from: i64, to: i64) -> Result<()> {
        for table in ["scrobblings", "stats", "preferences"] {
            self.conn.execute(
                &format!("UPDATE OR IGNORE {table} SET manga_id = ?2 WHERE manga_id = ?1"),
                [from, to],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_link_per_service() {
        let db = Storage::open_in_memory().unwrap();
        let link = Scrobbling {
            scrobbler: 2,
            id: 10,
            manga_id: 1,
            target_id: 30013,
            status: Some("CURRENT".into()),
            chapter: 4,
            comment: None,
            rating: 0.5,
        };
        db.upsert_scrobbling(&link).unwrap();
        let again = Scrobbling {
            id: 11,
            chapter: 5,
            ..link.clone()
        };
        db.upsert_scrobbling(&again).unwrap();
        db.upsert_scrobbling(&Scrobbling {
            scrobbler: 3,
            ..link.clone()
        })
        .unwrap();
        assert_eq!(db.scrobblings(Some(1)).unwrap()[0], again);
        assert_eq!(db.scrobblings(Some(1)).unwrap().len(), 2);
        db.move_records(1, 9).unwrap();
        assert!(db.scrobblings(Some(1)).unwrap().is_empty());
        db.delete_scrobbling(2, 9).unwrap();
        assert_eq!(db.scrobblings(None).unwrap().len(), 1);
    }

    /// Backups imported before this version kept these sections as text.
    #[test]
    fn records_kept_from_backups_move_into_their_tables() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        for sql in &crate::schema::MIGRATIONS[..5] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            r#"PRAGMA user_version = 5;
            INSERT INTO manga (manga_id, title, url, public_url, rating, nsfw, cover_url, source)
                VALUES (9007199254740993, 't', '/', '/', 0, 0, '', 'TEST');
            INSERT INTO preserved_backup_sections VALUES
                ('statistics', '[{"manga_id":9007199254740993,"started_at":1,"duration":2,"pages":3},{"manga_id":5,"started_at":1,"duration":2,"pages":3}]'),
                ('scrobbling', '[{"scrobbler":2,"id":7,"manga_id":9007199254740993,"target_id":8,"status":null,"chapter":3,"comment":"x","rating":0.5},{"odd":1}]'),
                ('saved_filters', '[]');"#,
        )
        .unwrap();
        let db = Storage::init(conn).unwrap();
        assert_eq!(db.sessions(None, 0).unwrap()[0].manga_id, 9_007_199_254_740_993);
        assert_eq!(db.sessions(None, 0).unwrap().len(), 1);
        let links = db.scrobblings(None).unwrap();
        assert_eq!(
            (links.len(), links[0].target_id, links[0].status.as_deref()),
            (1, 8, None)
        );
    }
}
