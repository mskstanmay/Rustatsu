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
];
