# AGENTS.md: handoff for coding agents (Codex, Claude, ...)

Read this whole file before changing anything. It is the single source of truth for project
state, environment quirks and the rules the owner set. Also see `ROADMAP.md` (phase plan +
progress notes) and `README.md` (crate overview, commands).

## 1. What this project is

**Rustatsu** is a Rust port of **Kotatsu**, a discontinued open-source Android manga reader
(`t:\Git Repos\Kotatsu`, Kotlin, ~80k lines), and of its source library **kotatsu-parsers**
(`t:\Git Repos\kotatsu-parsers`, 1,261 sources, ~75k lines). The parsers checkout is commit
`4d1e521a`, the exact version Kotatsu 9.4.1 shipped with. Both repos are read-only references.

- **Owner's end goal: an Android app.** Agreed plan: build the **desktop app first** (Tauri 2),
  then an Android version (Phase 8, Tauri 2 Android + touch UI). Keep the Rust core
  platform-neutral and keep UI logic separable from the desktop layout.
- Licence: GPL-3.0-or-later (derived from Kotatsu; keep attribution).

## 2. Owner's rules (must follow)

1. **Do not install software** (toolchains, SDKs, CLIs, system packages) without asking first.
   Cargo/Gradle *project* dependencies are fine.
2. **Do not commit or push** unless the owner asks. Nothing has been committed yet; the repo
   is `git init`-ed on `main` with everything untracked.
3. **Do not try to bypass anti-bot protection** (UA spoofing tricks, challenge solvers). Such
   sources wait for the planned webview flow (Phase 6). Report them as blocked.
4. Confirm platform/UI decisions with the owner before writing UI code for a new platform.
5. Keep behaviour identical to upstream Kotlin unless it is clearly a bug; comment every
   deliberate deviation. Parity is verified with the oracle (section 6).

## 3. Environment (Windows 11, owner's machine)

- Rust stable (MSVC) is installed at `T:\Software\Rust` (`CARGO_HOME=T:\Software\Rust\cargo`,
  `RUSTUP_HOME=T:\Software\Rust\rustup`, on the user PATH). Shells started earlier may lack it:
  ```sh
  export PATH="/t/Software/Rust/cargo/bin:$PATH" CARGO_HOME='T:\Software\Rust\cargo' RUSTUP_HOME='T:\Software\Rust\rustup'
  ```
- Visual Studio Build Tools: `T:\Software\VisualStudio\Community` (vswhere does not list it,
  linking works anyway). JDK 21: `T:\Software\Java` (`JAVA_HOME='T:\Software\Java'`).
  Gradle 9.0.0 is cached in `~/.gradle`. Android SDK at `%LOCALAPPDATA%\Android\Sdk`
  (platforms 35/37); **no NDK, no Rust android targets, no tauri-cli** (ask before installing).
- Git Bash rewrites args like `/manga/1` into Windows paths: prefix with `MSYS_NO_PATHCONV=1`.

### Pitfalls that already cost time

- **Never run two cargo commands at the same time** in this workspace. Twice, concurrent builds
  corrupted dependency metadata (`only metadata stub found for rlib dependency core`). If it
  happens, just rebuild alone.
- **Launching the desktop app**: start it from PowerShell (`Start-Process -PassThru`) and stop
  it with `taskkill /PID <id> /T /F`. Killing it from Git Bash leaves `msedgewebview2.exe`
  helpers holding the profile, and the next launch fails with `0x800700AA`.
- Live sites rot: of 312 Madara sources not marked broken, only ~50 answer. A failure that
  upstream Kotlin also has is not a porting bug (check with the oracle).

## 4. Workspace layout

| Path | What | Ported from |
|---|---|---|
| `crates/model` | Manga/Chapter/Page/Tag/filters/enums; `generate_uid` (bit-identical ids) | `parsers/model`, `generateUid` |
| `crates/net` | reqwest client, cookie jar, per-source headers (UA, Referer), Cloudflare/429 detection, OkHttp-style form encoding | `OkHttpWebClient`, `CommonHeadersInterceptor`, `CloudFlareHelper` |
| `crates/parsers` | `MangaParser` trait, `ParserContext`, `ParserBase`, utils, registry | `MangaParser`, `MangaLoaderContext`, `AbstractMangaParser` |
| ↳ `src/util/` | `html.rs` (Jsoup-like Element API), `selector.rs` (Jsoup pseudo-classes `:contains` `:containsOwn` `:containsData` `:matches` `:eq/:lt/:gt`), `date.rs` (`SimpleDateFormat` port, JVM month tables, Julian cutover), `crypto.rs` (CryptoAES/OpenSSL), `json.rs`, `locale.rs`, `url.rs`, `chapters.rs` | `util/*` |
| ↳ `src/sites/` | Hand-ported sources: `all/mangadex.rs`, `en/mangapill.rs` | `site/all/MangaDexParser.kt`, `site/en/MangaPill.kt` |
| ↳ `src/engines/` | Template engines: `madara.rs` (live, 490 sources), `mangareader.rs` (**written, not wired**) | `site/madara/MadaraParser.kt`, `site/mangareader/MangaReaderParser.kt` |
| ↳ `sources/madara.toml` | 491 Madara sources as data (generated, **do not hand-edit**); skip list with reasons at the end | Madara subclasses |
| `crates/storage` | SQLite (Kotatsu table/column names), history, favourites + categories, bookmarks, source settings, **Kotatsu `.bk.zip` backup import** | Room entities, `BackupRepository` |
| `crates/app` | Tauri 2 desktop app; `ui/` is plain HTML/JS (no build step); `rimg://` protocol proxies images with source headers | Kotatsu UI (rewritten) |
| `crates/cli` | `rustatsu` CLI: `sources`, `list`, `details`, `pages`, `filters`, `download`, `--json` | — |
| `crates/kt2toml` | Converts upstream template subclasses (value-only `override val`s) into TOML packs | — |
| `crates/oracle-diff` + `oracle/` | Kotlin harness running the ORIGINAL parsers (JitPack jar of the pinned commit) + JSON differ | test `MangaLoaderContextMock` |

Key design facts:
- Source `name` must equal upstream's enum name (e.g. `MANGADEX`): it feeds ids stored in
  Kotatsu backups. Tag id = `long_hash_code("<key>_<SOURCE>")`.
- `scraper::Html` is not `Send`: fetch first, then parse in a sync helper; never hold a
  `Document` across `.await`.
- Selectors coming from data are validated at pack load (`try_selector`); invalid sources
  are skipped (`MSYPUBLISHER` is a known upstream bug, see `registry.rs` test).
- JSON field names are camelCase and enum names SCREAMING_SNAKE (match Kotlin) so outputs diff.

## 5. Status (2026-12-16)

| Phase | Status |
|---|---|
| 0 Foundations | ✅ |
| 1 Parser runtime, CLI, oracle | ✅ (MangaDex blocked by its `/edge/challenge` anti-bot page; upstream fails identically) |
| 2 Template engines | 🟡 ~40%: Madara done + oracle-verified (6/6 live sites exact match); MangaReader engine written, not wired |
| 3 Storage | 🟡 ~35%: SQLite + backup import done; export, CBZ downloads missing |
| 4 Desktop app | 🟡 ~25%: browse/details/reader/library/history/settings UI; verified browse + images live |
| 5 Downloads+tracker, 6 Hard sources (webview, evaluateJs), 7 Extras, 8 Android | ⬜ |

Tests: 60 pass (`cargo test --workspace`), clippy `-D warnings` clean, fmt clean.
Sources loaded: 492 (2 bespoke + 490 Madara).

## 6. How to verify

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                      # offline, no network
# Oracle parity (needs JDK 21; build once):  (cd oracle && ./gradlew installDist)
MSYS_NO_PATHCONV=1 oracle/compare.sh list <SOURCE>
MSYS_NO_PATHCONV=1 oracle/compare.sh details <SOURCE> <manga-url>     # Madara: DIFF_ARGS="--ignore description"
MSYS_NO_PATHCONV=1 oracle/compare.sh pages <SOURCE> <chapter-url>
```
`oracle-diff` compares numbers numerically and treats Kotlin `Set` fields (tags, authors,
altTitles, available*) as unordered. Run oracle comparisons one at a time (cargo rule above).

Find live sources quickly: `./target/debug/rustatsu --json list <SOURCE>` and count results.

App smoke test (PowerShell): set `$env:RUSTATSU_START_ROUTE='#/browse/MANGAPILL'`,
`$env:RUST_LOG='info,rustatsu_app=debug,rustatsu=debug'`, `Start-Process` the exe with
stdout redirected, wait ~25 s, `taskkill /T /F`. UI errors/CSP violations are forwarded to
the log (`rustatsu::ui`), images log as `rustatsu_app::images`.

## 7. Next tasks (in order)

1. **Wire the MangaReader engine** (`crates/parsers/src/engines/mangareader.rs`, tests pass):
   - `kt2toml`: add an `EngineSpec` for `mangareader` (base class `MangaReaderParser`, dir
     `mangareader`). Constructor has 5 args: `pageSize`, `searchPageSize` (named or positional)
     → TOML `page_size`, `search_page_size`. Properties map 1:1 to `MangaReaderConfig` fields
     (`listUrl`→`list_url`, `datePattern`, `sourceLocale`, `selectMangaList`,
     `selectMangaListImg`, `selectMangaListTitle`, `selectChapter`,
     `detailsDescriptionSelector`, `encodedSrc`, `selectScript`, `selectPage`,
     `selectTestScript`, `isNetShieldProtected`).
   - 174 subclasses override `filterCapabilities` as
     `get() = super.filterCapabilities.copy(isTagsExclusionSupported = false, ...)`: parse that
     form and map `isMultipleTagsSupported`/`isTagsExclusionSupported`/`isSearchSupported`/
     `isSearchWithFiltersSupported` → `multiple_tags_supported` etc. Reject anything else.
   - Expect ~236 of 262 to convert. Generate `crates/parsers/sources/mangareader.toml`, load it
     in `registry.rs` next to `MADARA_PACK`, add a pack-loads-completely test like Madara's.
   - Oracle-check several live MangaReader sites (list + details + pages); fix diffs.
2. Engine options for common Madara skip reasons (`first_page = 1` via `init` blocks: 7
   sources; literal `availableSortOrders` lists), then the next templates by size:
   zeistmanga (51), onemanga (25), wpcomics (18), mmrcms (17), keyoapp (17), madtheme (12), ...
3. Storage: backup export (same zip/JSON format), local CBZ library + chapter downloads
   (Kotatsu-compatible `index.json`; see `Kotatsu/app/.../local/data`).
4. App: on-disk image cache for `rimg`, filter UI (tags/states), per-source settings
   (domain mirror), download queue UI, reader polish. Persist the cookie jar.
5. Later phases per `ROADMAP.md`. Phase 8 (Android) needs installs: ask the owner first.

## 8. Conventions

- Port faithfully; put the upstream file name in the module doc; mark quirks with comments.
- Data-driven sources are generated (`cargo run -p rustatsu-kt2toml -- --parsers ../kotatsu-parsers --engine <name>`); never edit generated TOML by hand.
- Every port gets offline fixture tests; live checks go through the oracle.
- Remote text in the UI is inserted with `textContent` only (never `innerHTML`); CSP lives in
  `crates/app/tauri.conf.json`.
- Update `ROADMAP.md` progress notes and this file's status section when you finish a task.
