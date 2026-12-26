//! SQLite schema. Table and column names follow Kotatsu's Room database (v27) so
//! data maps one-to-one, but this is our own schema with its own migrations: it is
//! not meant to open Kotatsu's `kotatsu-db` file directly (use backups for that).

/// Migrations in order; `PRAGMA user_version` stores how many have been applied.
pub const MIGRATIONS: &[&str] = &[
    // 1: core library tables
    r#"
    CREATE TABLE manga (
        manga_id        INTEGER PRIMARY KEY NOT NULL,
        title           TEXT NOT NULL,
        alt_title       TEXT,
        url             TEXT NOT NULL,
        public_url      TEXT NOT NULL,
        rating          REAL NOT NULL,
        nsfw            INTEGER NOT NULL,
        content_rating  TEXT,
        cover_url       TEXT NOT NULL,
        large_cover_url TEXT,
        state           TEXT,
        author          TEXT,
        source          TEXT NOT NULL,
        description     TEXT
    );
    CREATE TABLE tags (
        tag_id  INTEGER PRIMARY KEY NOT NULL,
        title   TEXT NOT NULL,
        key     TEXT NOT NULL,
        source  TEXT NOT NULL,
        pinned  INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE manga_tags (
        manga_id INTEGER NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        tag_id   INTEGER NOT NULL REFERENCES tags(tag_id) ON DELETE CASCADE,
        PRIMARY KEY (manga_id, tag_id)
    );
    CREATE INDEX index_manga_tags_tag_id ON manga_tags(tag_id);
    CREATE TABLE chapters (
        chapter_id  INTEGER NOT NULL,
        manga_id    INTEGER NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        name        TEXT NOT NULL,
        number      REAL NOT NULL,
        volume      INTEGER NOT NULL,
        url         TEXT NOT NULL,
        scanlator   TEXT,
        upload_date INTEGER NOT NULL,
        branch      TEXT,
        source      TEXT NOT NULL,
        "index"     INTEGER NOT NULL,
        PRIMARY KEY (manga_id, chapter_id)
    );
    CREATE TABLE history (
        manga_id   INTEGER PRIMARY KEY NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        chapter_id INTEGER NOT NULL,
        page       INTEGER NOT NULL,
        scroll     REAL NOT NULL,
        percent    REAL NOT NULL,
        deleted_at INTEGER NOT NULL DEFAULT 0,
        chapters   INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX index_history_updated_at ON history(updated_at);
    CREATE TABLE favourite_categories (
        category_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
        created_at  INTEGER NOT NULL,
        sort_key    INTEGER NOT NULL,
        title       TEXT NOT NULL,
        "order"     TEXT NOT NULL DEFAULT 'NEWEST',
        track       INTEGER NOT NULL DEFAULT 1,
        show_in_lib INTEGER NOT NULL DEFAULT 1,
        deleted_at  INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE favourites (
        manga_id    INTEGER NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        category_id INTEGER NOT NULL REFERENCES favourite_categories(category_id) ON DELETE CASCADE,
        sort_key    INTEGER NOT NULL DEFAULT 0,
        pinned      INTEGER NOT NULL DEFAULT 0,
        created_at  INTEGER NOT NULL,
        deleted_at  INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (manga_id, category_id)
    );
    CREATE INDEX index_favourites_category_id ON favourites(category_id);
    CREATE TABLE bookmarks (
        manga_id   INTEGER NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        page_id    INTEGER NOT NULL,
        chapter_id INTEGER NOT NULL,
        page       INTEGER NOT NULL,
        scroll     INTEGER NOT NULL,
        image      TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        percent    REAL NOT NULL,
        PRIMARY KEY (manga_id, page_id)
    );
    CREATE TABLE sources (
        source    TEXT PRIMARY KEY NOT NULL,
        enabled   INTEGER NOT NULL,
        sort_key  INTEGER NOT NULL,
        added_in  INTEGER NOT NULL DEFAULT 0,
        used_at   INTEGER NOT NULL DEFAULT 0,
        pinned    INTEGER NOT NULL DEFAULT 0,
        cf_state  INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE source_settings (
        source TEXT NOT NULL,
        key    TEXT NOT NULL,
        value  TEXT NOT NULL,
        PRIMARY KEY (source, key)
    );
    "#,
    // 2: values from Kotatsu's settings and reader-grid backup sections.
    r#"
    CREATE TABLE backup_settings (
        section TEXT NOT NULL,
        key     TEXT NOT NULL,
        value   TEXT NOT NULL,
        PRIMARY KEY (section, key)
    );
    "#,
    // 3: retain Kotatsu backup sections until their features are implemented.
    r#"
    CREATE TABLE preserved_backup_sections (
        name TEXT PRIMARY KEY NOT NULL,
        json TEXT NOT NULL
    );
    "#,
    // 4: new-chapter tracker (Kotatsu `TrackEntity` / `TrackLogEntity`).
    r#"
    CREATE TABLE tracks (
        manga_id          INTEGER PRIMARY KEY NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        last_chapter_id   INTEGER NOT NULL,
        chapters_new      INTEGER NOT NULL,
        last_check_time   INTEGER NOT NULL,
        last_chapter_date INTEGER NOT NULL,
        last_result       INTEGER NOT NULL,
        last_error        TEXT
    );
    CREATE TABLE track_logs (
        id         INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
        manga_id   INTEGER NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        chapters   TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        unread     INTEGER NOT NULL DEFAULT 1
    );
    CREATE INDEX index_track_logs_manga_id ON track_logs(manga_id);
    "#,
    // 5: settings of the app itself (Kotatsu keeps these in SharedPreferences).
    r#"
    CREATE TABLE app_settings (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    );
    "#,
    // 6: statistics, tracker links and suggestions, with the records kept from backups.
    // `stats` hangs on `manga` instead of `history` (deviation): clearing old history rows
    // after a sync must not take the statistics with it.
    r#"
    CREATE TABLE stats (
        manga_id   INTEGER NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        started_at INTEGER NOT NULL,
        duration   INTEGER NOT NULL,
        pages      INTEGER NOT NULL,
        PRIMARY KEY (manga_id, started_at)
    );
    CREATE TABLE scrobblings (
        scrobbler INTEGER NOT NULL,
        id        INTEGER NOT NULL,
        manga_id  INTEGER NOT NULL,
        target_id INTEGER NOT NULL,
        status    TEXT,
        chapter   INTEGER NOT NULL,
        comment   TEXT,
        rating    REAL NOT NULL,
        PRIMARY KEY (scrobbler, id, manga_id)
    );
    CREATE TABLE suggestions (
        manga_id   INTEGER PRIMARY KEY NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        relevance  REAL NOT NULL,
        created_at INTEGER NOT NULL
    );
    INSERT OR IGNORE INTO stats (manga_id, started_at, duration, pages)
        SELECT value ->> 'manga_id', value ->> 'started_at', value ->> 'duration', value ->> 'pages'
        FROM preserved_backup_sections AS kept, json_each(kept.json)
        WHERE name = 'statistics' AND value ->> 'manga_id' IN (SELECT manga_id FROM manga);
    INSERT OR IGNORE INTO scrobblings (scrobbler, id, manga_id, target_id, status, chapter, comment, rating)
        SELECT value ->> 'scrobbler', value ->> 'id', value ->> 'manga_id', value ->> 'target_id',
               value ->> 'status', value ->> 'chapter', value ->> 'comment', value ->> 'rating'
        FROM preserved_backup_sections AS kept, json_each(kept.json) WHERE name = 'scrobbling';
    DELETE FROM preserved_backup_sections WHERE name IN ('statistics', 'scrobbling');
    "#,
    // 7: per-title settings (Kotatsu `MangaPrefsEntity`) and saved filters.
    r#"
    CREATE TABLE preferences (
        manga_id                INTEGER PRIMARY KEY NOT NULL REFERENCES manga(manga_id) ON DELETE CASCADE,
        cf_brightness           REAL NOT NULL,
        cf_contrast             REAL NOT NULL,
        cf_invert               INTEGER NOT NULL,
        cf_grayscale            INTEGER NOT NULL,
        cf_book                 INTEGER NOT NULL,
        title_override          TEXT,
        cover_override          TEXT,
        content_rating_override TEXT
    );
    CREATE TABLE saved_filters (
        source TEXT NOT NULL,
        name   TEXT NOT NULL,
        filter TEXT NOT NULL,
        PRIMARY KEY (source, name)
    );
    INSERT OR IGNORE INTO saved_filters (source, name, filter)
        SELECT value ->> 'source', value ->> 'name', value -> 'filter'
        FROM preserved_backup_sections AS kept, json_each(kept.json) WHERE kept.name = 'saved_filters';
    DELETE FROM preserved_backup_sections WHERE name = 'saved_filters';
    "#,
    // 8: the reader layout of a title, which the page kept in its own storage until then.
    r#"
    ALTER TABLE preferences ADD COLUMN mode INTEGER;
    "#,
];
