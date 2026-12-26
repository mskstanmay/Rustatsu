# AGENTS.md: handoff for coding agents (Codex, Claude, ...)

Read this whole file before changing anything. It is the single source of truth for project
state, environment quirks and the rules the owner set. Also see `ROADMAP.md` (phase plan +
progress notes) and `README.md` (crate overview, commands). If `HANDOFF.md` exists, it describes
unfinished work.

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
2. **Do not commit or push** unless the owner asks. Commit straight to `main`, no branches, one topic
   per commit, short messages.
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
  (platforms 35/36/37), NDK r28c in `T:\Software\AndroidNdk`, Rust target `aarch64-linux-android`. tauri-cli runs through `npx`.
  `android.sh` keeps the downloads of Gradle and npm in `T:\Software\GradleHome` and `T:\Software\npm-cache`; SDK platform 36 is a link to `T:`.
  Ask before installing anything else; `tauri android init` needs `--skip-targets-install`.
- Git Bash rewrites args like `/manga/1` into Windows paths: prefix with `MSYS_NO_PATHCONV=1`.

### Pitfalls that already cost time

- **Never run two cargo commands at the same time** in this workspace. Twice, concurrent builds
  corrupted dependency metadata (`only metadata stub found for rlib dependency core`). If it
  happens, just rebuild alone.
- **Launching the desktop app**: start it from PowerShell (`Start-Process -PassThru`) and stop
  it with `taskkill /PID <id> /T /F`. Killing it from Git Bash leaves `msedgewebview2.exe`
  helpers holding the profile, and the next launch fails with `0x800700AA`.
- **64-bit ids never cross into JavaScript as numbers.** They lose precision above 2^53 (this
  corrupted stored ids until 2026-12-25). Commands take and return `ipc::Js<T>` / `ipc::Id`,
  which turn `id`, `mangaId`, `chapterId` and `pageId` into decimal strings.
- Synchronous Tauri commands run outside the Tokio runtime: use `tauri::async_runtime::spawn`,
  because `tokio::spawn` panics there and takes the app down.
- Commands that touch the library, files or settings are `#[tauri::command(async)]`. Without it they run on
  the window's thread, and the whole window freezes while e.g. a backup import holds the database.
- **A new setting** goes into `UI_SETTINGS` (`commands.rs`) and into `APP_SETTINGS` (`storage/src/backup.rs`) or
  into the exceptions of the test `every_setting_is_in_backups_or_left_out_on_purpose`. UI preferences
  (`prefs` in `core.js`) live in the library as `ui_prefs`; local storage only holds a copy.
- **The default data directory holds the owner's real library** (imported Kotatsu backup, ~400
  titles). Test with `RUSTATSU_DATA_DIR=<temp dir>`; it also separates the WebView2 profile.
- **WebView2 leaves `Partitioned` cookies out of `cookies_for_url`**, and Cloudflare's
  `cf_clearance` is one. `browser.rs` picks those from `cookies()` (all cookies) instead.
- **`cargo remove` also deletes `[profile.*.package.<x>]` sections** of the workspace file for packages that are no direct
  dependency (`blake2`). Look at `git diff Cargo.toml` afterwards.
- **The computer has 8 GB of memory.** Full builds with 16 jobs fill it and enlarge the page file on `C:` by many GB. Use
  `CARGO_BUILD_JOBS=3` and `nice -n 19`, as `crates/app/android.sh` does.
- Commands that call Kotlin (`platform.rs`) must be `#[tauri::command(async)]`: it answers on the window's thread, which would wait for itself.
- Live sites rot: of 312 Madara sources not marked broken, only ~50 answer. A failure that
  upstream Kotlin also has is not a porting bug (check with the oracle).

## 4. Workspace layout

| Path | What | Ported from |
|---|---|---|
| `crates/model` | Manga/Chapter/Page/Tag/filters/enums; `generate_uid` (bit-identical ids) | `parsers/model`, `generateUid` |
| `crates/net` | reqwest client, `network.rs` (proxy, DNS over HTTPS), cookie jar, per-source headers (UA, Referer), Cloudflare/429 detection, OkHttp-style form encoding | `OkHttpWebClient`, `CommonHeadersInterceptor`, `CloudFlareHelper` |
| `crates/parsers` | `MangaParser` trait, `ParserContext`, `ParserBase`, `explore.rs` (opening links, related titles, mirror switching), utils, registry | `MangaParser`, `MangaLoaderContext`, `AbstractMangaParser` |
| ↳ `src/util/` | `html.rs` (Jsoup-like Element API), `selector.rs` (Jsoup pseudo-classes `:contains` `:containsOwn` `:containsData` `:matches` `:eq/:lt/:gt`), `date.rs` (`SimpleDateFormat` port, JVM month tables, Julian cutover), `crypto.rs` (CryptoAES/OpenSSL), `json.rs`, `locale.rs`, `url.rs`, `chapters.rs`, `js.rs` (sandboxed `evaluateJs`), `bitmap.rs` (unscrambling) | `util/*` |
| ↳ `src/sites/<lang>/` | Hand-ported sources, one file each (`sites/mod.rs` has the registry entries and the shared `prelude`) | `site/<lang>/*.kt` |
| ↳ `src/engines/` | Template engines: Madara, MangaReader, ZeistManga, OneManga, PizzaReader, FoolSlide, Guya, Liliana, FuzzyDoodle, Manga18, Gattsu, Gallery, GalleryAdults, WpComics. Variants that override functions sit in a `HAND_PACK` const per engine | `site/madara/MadaraParser.kt`, `site/mangareader/MangaReaderParser.kt` |
| ↳ `sources/updates/` | 13 sources from maintained forks of kotatsu-parsers (new, or moved sites). They win over an older entry of the same name; `origin` names the fork and commit | Kotatsu-Redo, wakeup |
| ↳ `sources/madara.toml` | 491 Madara sources as data (generated, **do not hand-edit**); skip list with reasons at the end | Madara subclasses |
| `crates/storage` | SQLite (Kotatsu table/column names), history, favourites + categories, bookmarks, source settings, `library.rs` (sorting, quick filters), `prefs.rs` (reader and name overrides per title, saved filters), **Kotatsu `.bk.zip` backup import** | Room entities, `BackupRepository` |
| `crates/services` | Clients without UI: `trackers.rs` (AniList, MyAnimeList, Kitsu, Shikimori), `oauth.rs` (login through the system browser), `sync.rs`, `discord.rs` | `scrobbling/*`, `sync/*` |
| `crates/app` | Tauri 2 desktop app; `ui/` is plain HTML/ES modules (no build step): `js/core.js` shared helpers, `js/format.js` texts without DOM, `js/app.js` router, `js/reader.js` plus `js/reader/*` (`logic.js` is the part without DOM), one file per view (`js/search.js` with `js/match.js` for misspelled titles, `js/welcome.js` for the first start, `js/help.js` for the keys, `js/motion.js` for all movement); `ui-tests/` runs in Node, `ui-tests/smoke/` drives the real app; `rimg://` protocol proxies images with source headers. Rust: `ipc.rs` (id-safe JSON), `downloads.rs` (`Queue`: the jobs and their file), `tracker.rs` (new chapters), `library.rs` (branches, migration), `browser.rs` (website window for checks and logins), `notify.rs`, `stats.rs`, `scrobbling.rs`, `suggestions.rs`, `presence.rs` (Discord), `lock.rs`, `sync.rs`, `window.rs` (place and size), `platform.rs` (what computers and Android do differently), `update.rs` (the app replaces itself with the newest GitHub release), `local.rs` (comics on this computer), `explore.rs` (browse, filters, links), `network.rs` (proxy, DNS, image services), `backups.rs` (import with progress, export, automatic backup), `privacy.rs` (reading without history, hiding 18+) | Kotatsu UI (rewritten) |
| `crates/cli` | `rustatsu` CLI: `sources`, `check-sites`, `list`, `details`, `pages`, `filters`, `image`, `download`, `--json` | — |
| `crates/kt2toml` | Converts upstream template subclasses (value-only `override val`s) into TOML packs | — |
| `crates/oracle-diff` + `oracle/` | Kotlin harness running the ORIGINAL parsers (JitPack jar of the pinned commit) + JSON differ. `sample_check.py` runs both sides on local sample pages (`samples.py`) | test `MangaLoaderContextMock` |
| `docs/` | Project page for GitHub Pages: plain HTML/CSS/JS, no build step, relative links only. Colours, fonts and the slanted gutter come from the app's `style.css`. Screenshots show the real app with a temporary library of public-domain picture books (never use covers from sources). Source counts and the status lists are written by hand: update them with section 5 | — |

Key design facts:
- Source `name` must equal upstream's enum name (e.g. `MANGADEX`): it feeds ids stored in
  Kotatsu backups. Tag id = `long_hash_code("<key>_<SOURCE>")`.
- `scraper::Html` is not `Send`: fetch first, then parse in a sync helper; never hold a
  `Document` across `.await`.
- Selectors coming from data are validated at pack load (`try_selector`); invalid sources
  are skipped (`MSYPUBLISHER` is a known upstream bug, see `registry.rs` test).
- JSON field names are camelCase and enum names SCREAMING_SNAKE (match Kotlin) so outputs diff.

## 5. Status (2026-12-26)

| Phase | Status |
|---|---|
| 0 Foundations | ✅ |
| 1 Parser runtime, CLI, oracle | ✅ (MangaDex blocked by its `/edge/challenge` anti-bot page; upstream fails identically) |
| 2 Template engines | ✅ for sites that work: 14 engines plus 55 hand-ported site files. Every source the Kotlin original could still read on 2026-12-25 is ported except EXHENTAI (left out on purpose), plus 11 that upstream can no longer read. Every registered source with an account in Kotatsu has its login |
| 3 Storage | ✅ SQLite, Kotatsu backup import/export (all sections round-trip), source settings, CBZ downloads |
| 4 Desktop app | ✅ Redesigned 2026-12-25; the rest of Kotatsu's features followed on 2026-12-26 (ROADMAP "Remaining Kotatsu features", with the list of what was left out on purpose). Every screen checked in the real app. Made easier to use on 2026-12-26 (ROADMAP "Ease of use" and "Movement"). Linux and macOS: packages build and start on GitHub; parked by the owner |
| 5 Downloads+tracker | ✅ including Windows notifications |
| 6 Hard sources | ✅ mechanisms (browser window, evaluateJs, unscrambling, login). The owner passed one real check (READCOMICSONLINE): the cookie is taken over since 2026-12-26, but that site shows no titles; the owner said to leave it. 21 protected sites match Kotlin on sample pages but were never read live (list in ROADMAP) |
| 7 Extras | ✅ statistics, trackers, suggestions, Discord, app lock, sync; tested with stand-in servers, not with real accounts |
| 8 Android | 🔨 first version published 2026-12-27 as `Rustatsu.apk` in release 0.1.0; runs on the owner's phone (Android 17). Open: the rest of the phone checklist, website checks and logins, background work, notifications (`HANDOFF.md`) |

Sources (2026-12-26): 829 registered, **223 enabled** (29 of them are one site, MangaBall, in 29 languages). The other 606 are listed with reasons in
`crates/parsers/sources/disabled-sources.txt` (mostly dead sites, then anti-bot ones). The
126 that ask for a check or a login appear in the app under "Ask for a browser check"; the rest are hidden but still resolve by name
(`rustatsu sources --all`, `registry::all_sources()`). Tests (279 Rust, 27 UI), clippy, fmt and the sample comparison (347 cases) pass. All 413 unregistered, non-broken upstream
sources were run through the Kotlin original with `oracle sweep`: 78 worked, 183 were dead, 66
blocked, 86 failed in Kotlin too. New sources come from maintained forks and newer sites instead (`HANDOFF.md`).

Desktop: every screen was driven and screenshotted in the real app. The owner's library is a
real Kotatsu import. ComicK (COMICK_FUN, 152 titles) works again since 2026-12-26; many others belong to blocked or
dead sources (MANGADEX 41, BATOTO 30, LIKEMANGA 23), which is why "Find on other sources"
and progress migration exist. LIKEMANGA, MANGAGEKO and NINEMANGA_EN were checked: dead or empty in Kotlin too.
Backup export and import were run through the new UI with a copy of that library.
Project page: https://mskstanmay.github.io/Rustatsu/, served by GitHub Pages from `docs/` on `main`. Every push that
changes `docs/` puts it online; there is no workflow file. To look at it first: `python -m http.server -d docs`.
History and evidence: `ROADMAP.md` "Status history" and `reports/`.

## 6. How to verify

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                      # offline, no network
node --test "crates/app/ui-tests/*.test.mjs"  # UI logic, imports, UI commands against lib.rs, contrast
# Oracle parity (needs JDK 21; build once):  (cd oracle && ./gradlew installDist)
MSYS_NO_PATHCONV=1 oracle/compare.sh list <SOURCE>
MSYS_NO_PATHCONV=1 oracle/compare.sh details <SOURCE> <manga-url>     # Madara: DIFF_ARGS="--ignore description"
MSYS_NO_PATHCONV=1 oracle/compare.sh pages <SOURCE> <chapter-url>
```
To check many sources at once, run the harness with `sweep <file of names>`: it does
list/details/pages with the original parsers and prints one JSON line per source.
`oracle-diff` compares numbers numerically and treats Kotlin `Set` fields (tags, authors,
altTitles, available*) as unordered. Run oracle comparisons one at a time (cargo rule above).

Sites that cannot be read live: `python oracle/sample_check.py [SOURCE ...] [--verbose]` (JDK on PATH,
debug CLI and oracle built, ~10 s) gives the Kotlin original and the port the same local pages and
compares output, requests and page images. Deliberate deviations are listed per case (`known=`).

Find live sources quickly: `./target/debug/rustatsu --json list <SOURCE>` and count results. Run `./target/debug/rustatsu check-sites` to check registered domains. `check-lists` and `check-reading` exercise normal list or list/details/pages parsing for source names in a file. `--json` emits machine-readable reports.

Android: `crates/app/android.sh` from Git Bash builds a test APK (`crates/app/gen/android/app/build/outputs/apk/`), alone and not next
to another cargo command; `android.sh release` builds the signed app for GitHub (about 15 minutes the first time). `gen/android` is part of the repository; `BuildTask.kt`, the manifest and the Gradle files there were edited by hand.

App smoke test, the same on every system: `cargo build -p rustatsu-app`, then `node crates/app/ui-tests/smoke/run.mjs [folder]`
(from PowerShell; about 30 s; temporary library, no website; screenshots only on Linux and macOS). It puts `smoke/page.js` into the
page through `RUSTATSU_TEST_SCRIPT`, which only debug builds with `RUSTATSU_DATA_DIR` read. CI runs it on all three systems.
`packages.yml` (started by hand) builds the Linux and macOS packages.

Looking at one page (PowerShell): set `$env:RUSTATSU_START_ROUTE='#/browse/MANGAPILL'`,
`$env:RUST_LOG='info,rustatsu_app=debug,rustatsu=debug'`, `Start-Process` the exe with
stdout redirected, wait ~25 s, `taskkill /T /F`. UI errors/CSP violations are forwarded to
the log (`rustatsu::ui`), images log as `rustatsu_app::images`.

Visual test: set `RUSTATSU_DATA_DIR` to a temp directory and
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9333`, start the exe from the
PowerShell tool, then drive it over the DevTools protocol from Node (`/json` lists the page;
`Runtime.evaluate`, `Page.captureScreenshot`). Undo test settings such as a changed source address
afterwards. For updates, `RUSTATSU_TEST_UPDATES=http://127.0.0.1:<port>` stands in
for GitHub (`/latest`, same JSON; debug builds with a test library only). Debug builds send all tracker traffic to `RUSTATSU_TEST_SERVICES=http://127.0.0.1:<port>`. UI files are embedded at compile time, so touch
`crates/app/src/main.rs` and rebuild after editing them.

## 7. Next tasks (in order)

1. When the owner got into one protected site (see `HANDOFF.md`): compare the ports marked "not yet read
   live" in `disabled-sources.txt` with their real pages and fix them. Do not work on READCOMICSONLINE
   unless the owner asks.
2. Fix what turns up when the owner tries real tracker, sync and Discord accounts.
3. Sources broken upstream too: done as far as sensible. What is left out, and why, is in ROADMAP Phase 2.
4. Current order of work: see `HANDOFF.md` (the Android version; the owner's answers are there).

Security rules of the app: secrets go into `app_settings` under keys outside `UI_SETTINGS`; new
commands are refused while locked unless listed in `lock.rs`; website windows get no app commands. A login
kept in a website's local storage (`AuthProvider::storage_key`) is read by the app from its own window, stored as
`session_storage` in `source_settings`, and left out of backups.

## 8. Conventions

- Port faithfully; put the upstream file name in the module doc; mark quirks with comments.
- Data-driven sources are generated (`cargo run -p rustatsu-kt2toml -- --parsers ../kotatsu-parsers --engine <name> --exclude-domains crates/parsers/sources/excluded-domains.txt`); never edit generated TOML by hand.
- Every port gets offline fixture tests; live checks go through the oracle. Porting checklist:
  `.claude/skills/port-engine/SKILL.md`. Sources failing live checks go in
  `crates/parsers/sources/disabled-sources.txt` with a reason (hidden from the app, still loadable).
- Remote text in the UI is inserted with `textContent` only (never `innerHTML`); CSP lives in
  `crates/app/tauri.conf.json`.
- Update `ROADMAP.md` progress notes and this file's status section when you finish a task.
