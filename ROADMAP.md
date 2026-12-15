# Rustatsu roadmap

Porting Kotatsu (Android, ~80k lines of Kotlin) and kotatsu-parsers (1,261 sources, ~75k lines,
374 already marked `@Broken` upstream) to Rust.

## Decisions

1. **Desktop first, then Android** (confirmed 2026-12-16). The end goal is an Android app;
   the desktop app comes first. The Rust core (`model`, `net`, `parsers`, `storage`) stays
   platform-neutral so it is reused as-is on Android.
2. **UI: Tauri 2** with a web frontend. Its webview is needed anyway for Cloudflare and other
   browser challenges, `evaluateJs` and source logins, and Tauri 2 also targets Android, so
   the same app can later be built for phones with a touch-first layout.
3. **Sources as an updatable pack**, separate from the app binary.
4. **Kotatsu data compatibility**: same ids, importable backups, readable CBZ downloads.

## Key insight: templates

Madara (549 sources) and MangaReader (263) alone cover ~64% of all sources, and the median
subclass is ~13 lines (a domain plus a few flags). So the work is: port ~30 template engines,
turn their subclasses into data (TOML), and hand-port the rest by priority.

## Phases

| Phase | Scope | Status |
|---|---|---|
| 0. Foundations | Toolchain, workspace, CI, licence, `model` crate | ✅ Done |
| 1. Parser runtime | `MangaParser` trait, host context, `net`, helpers, first sources, CLI, oracle | ✅ Done (see notes) |
| 2. Template engines | Madara, MangaReader + `kt2toml` converter; Jsoup selector extensions | 🟡 Started (Madara done) |
| 3. Core data | SQLite schema (Room v27), favourites/history/bookmarks, backup import/export, CBZ | 🟡 Started |
| 4. Desktop UI MVP | Explore, search/filters, details, library, reader (paged, RTL, webtoon) | 🟡 Started |
| 5. Downloads + tracker | Download queue, new-chapter checks, notifications | |
| 6. Hard sources | Browser challenges via webview, `evaluateJs`, image descrambling, auth | |
| 7. Extras | Scrobblers, stats, suggestions, Discord RPC, app lock, sync | |
| 8. Android | Tauri 2 Android build, mobile/touch UI (bottom nav, gestures, touch reader) | |

### Phase 1 results

- Sources: **MangaPill** (HTML) and **MangaDex** (JSON API).
- MangaPill matches the Kotlin oracle exactly on `list` (incl. paging and search), `details`
  (incl. 1,217-chapter titles), `pages` and `filters`; chapter downloads work end to end.
- **MangaDex now redirects API clients to an anti-bot challenge page** (`/edge/challenge`); the
  original Kotlin parser fails the same way. Its parsing is covered by offline tests; live use
  needs the Phase 6 webview flow.

### Phase 2 progress

- **Jsoup selector extensions** (`util/selector.rs`): `:contains`, `:containsOwn`,
  `:containsData`, `:matches`, `:matchesOwn`, `:eq`, `:lt`, `:gt`, leading combinators.
- **`SimpleDateFormat` port** (`util/date.rs`) with JVM-generated month names for 16 locales,
  keeping JDK quirks (1970 default year, lenient overflow, root locale's short names).
- **`CryptoAES`** (`util/crypto.rs`), verified against OpenSSL output.
- **Madara engine** (`engines/madara.rs`) + **`kt2toml`**: 491 of 548 Madara subclasses are
  pure data in `sources/madara.toml`; the other 57 (function overrides, `init` blocks,
  computed values) are listed at the end of that file for hand porting. Load-time selector
  validation already caught one upstream bug (`MSYPUBLISHER`).
- Live: 50 of 312 non-broken Madara sites currently return listings (the rest are dead,
  blocked or Cloudflare-protected — upstream fails identically).
- **MangaReader engine written** (`engines/mangareader.rs`, offline tests pass) but NOT yet wired up.
  Resume here: (1) teach `kt2toml` the `mangareader` spec (5th ctor arg `searchPageSize`,
  `filterCapabilities = super.filterCapabilities.copy(isX = bool)` → `*_supported` keys);
  (2) generate `sources/mangareader.toml`; (3) load it in `registry.rs`; (4) oracle-check live sites.
- Then: zeistmanga, onemanga, wpcomics, mmrcms, …;
  engine options for common skip reasons (`first_page`, sort-order lists).

### Phase 3 progress

- `crates/storage`: SQLite with Kotatsu's table/column names (manga, tags, chapters,
  history, favourite categories, favourites, bookmarks, sources, source settings),
  Kotatsu's mapping rules (tag ids, newline-joined values, soft deletes).
- Kotatsu backup import (`.bk.zip`): categories, favourites, history, bookmarks, sources.
- Next: backup export, local CBZ library + downloads, settings/scrobbling sections.

### Phase 4 progress

- `crates/app`: Tauri 2 shell, plain HTML/JS UI (no build step): Library (categories),
  History, Sources (filter by language, hide broken), Browse (search, sort, infinite
  scroll), Details (chapters, continue reading, add to library), Reader (webtoon / paged
  LTR / RTL, keyboard, prefetch, progress saved), Settings (Kotatsu backup import).
- Images go through the `rimg` protocol so source headers (Referer) are sent.
- Next: image disk cache, filters UI, per-source settings, downloads, reader polish.

### Known gaps carried forward

- Cookie jar is in-memory; needs persisting (and sharing with the webview for Phase 6).
- Madara descriptions differ in whitespace from upstream (Jsoup pretty-prints `html()`).
- `Locale.getDisplayName` is a JVM-generated table (`util/locale.rs`) covering MangaDex
  languages; extend it as sources need.

## Porting a source

1. Read the Kotlin parser and copy its structure; keep upstream's source `name` unchanged.
2. Keep behavior identical unless it is clearly a bug; comment every deliberate deviation.
3. Never hold `scraper::Html` across an `.await`: fetch, then parse in a sync helper.
4. Add offline tests with captured HTML/JSON fixtures.
5. Verify live with `oracle/compare.sh` for `list`, `details`, `pages` and `filters`.
