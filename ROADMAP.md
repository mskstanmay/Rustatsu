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
| 2. Template engines | 14 engines, generated packs, hand-ported sites, parity coverage | ✅ Done: every source that still works in Kotlin except EXHENTAI (see notes) |
| 3. Core data | SQLite schema (Room v27), favourites/history/bookmarks, backup import/export, CBZ | ✅ Done |
| 4. Desktop UI MVP | Explore, search/filters, details, library, reader (paged, RTL, webtoon) | ✅ Done (see notes) |
| 5. Downloads + tracker | Download queue, new-chapter checks, notifications | ✅ Done |
| 6. Hard sources | Browser challenges via webview, `evaluateJs`, image descrambling, auth | ✅ Built; ports of challenge-protected sites wait for one real check by the owner (see notes) |
| 7. Extras | Scrobblers, stats, suggestions, Discord RPC, app lock, sync | ✅ Built; tested with stand-in servers, not with real accounts |
| 8. Android | Tauri 2 Android build, mobile/touch UI (bottom nav, gestures, touch reader) | first version published 2026-12-27, see `HANDOFF.md` |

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
- **`SimpleDateFormat`** (`util/date.rs`) preserves JVM month tables and date quirks. `CryptoAES`
  matches OpenSSL output.
- **Template engines**: Madara, MangaReader, ZeistManga and OneManga are wired. After dead-domain
  filtering, the registry has 645 sources: 402 Madara, 194 MangaReader, 23 ZeistManga, 24 OneManga
  and 2 bespoke parsers. `MSYPUBLISHER` is skipped for an upstream invalid selector.
- **Liveness audit (2026-12-16)**: 764 unique domains checked with ordinary HTTPS GETs. 399
  returned success or redirect, 85 were challenge-blocked, 24 returned other HTTP errors, 92
  timed out, 140 had DNS failures confirmed by a second lookup, seven had TLS failures and 13
  had other connection errors. Four DNS failures recovered on recheck and were retained. The
  140 dead domains plus one homepage returning 404 were removed from generated packs. Other
  failures remain listed until established as permanently unavailable. Full results are in
  `reports/`; exclusions are in `crates/parsers/sources/excluded-domains.txt`.
- Reachability does not prove parser correctness. Of 64 current general-manga/comics candidates
  with listing results, 50 passed list/details/pages checks. The Kotlin oracle matches those
  operations for four live sources across Madara, MangaReader and ZeistManga. Extend verified
  source coverage where it improves the user's ability to find and read manga.
- An additional 31 listed, non-broken sources of upstream HENTAI content type were checked:
  22 passed list/details/pages, bringing the sampled readable set to 72. TOONIZY and KANZENIN
  also matched Kotlin on all three operations. A five-page TSUNDOKU chapter downloaded as real
  JPEG/PNG files. Exact outcomes are in `reports/source-health-2026-12-16.md`.
- 2026-12-18: PizzaReader (8 sources) and FoolSlide (9 sources: 6 generated plus the
  3 `getDetails` overrides as `foolslide::HAND_PACK`) ported. Six PizzaReader sources pass
  list/details/pages; HASTATEAM and HASTATEAM_READER return 403 (anti-bot, blocked).
  Upstream PizzaReader fails on JVM org.json (`adult` is an int), so it has no oracle parity;
  the port reads it leniently and parses `alt_titles` and pages as JSON (upstream drops page 1).
  FoolSlide: DEATHTOLLSCANS matches Kotlin on list/details/pages, PZYKOSIS666HFANSUB on details;
  DEATHTOLLSCANS, MANGATELLERS and READNIFTEAM pass the 12 s reading check, while SEINAGI,
  SEINAGIADULTO and PZYKOSIS666HFANSUB work but take 24-42 s per list. MENUDO_FANSUB answered 507.
  Kotlin-oracle list sweep of other unported engines (sources with results): GalleryAdults 8/13,
  Manga18 4/5, Guya 4/4, Liliana 3/6, Gattsu 3/4, Gallery 3/3, KeyoApp 2/9; HotComics, Toomics
  and MadTheme return 0 (403 anti-bot or dead).

- **2026-12-25: remaining sources.** All 413 unregistered sources not marked broken were run
  through the original Kotlin parsers (`oracle sweep`): 78 worked (MANGAPILL was already
  ported), 183 dead, 66 blocked (403, login, JavaScript), 86 fail in Kotlin too. 75 of the 77 are
  ported and were read live end to end. CUUTRUYEN (scrambled page images) followed in Phase 6;
  EXHENTAI is left out on purpose. Remaining differences from Kotlin are commented in the code.
- Engine-wide parsing fixes found this way: `<noscript>` content is parsed like Jsoup does (some
  sites showed 1 page instead of all), scoped selectors no longer match ancestors outside
  their scope, `:has`/`:not` accept Jsoup extensions, and reader JSON may contain trailing
  commas and `!0`/`!1`. MANHWATOON, KOMIKDEWASA_ONLINE and MANHWAINDOICU work again.
- BORUTOEXPLORER, CAFECOMYAOI, EUPHORIASCAN, RICHTOSCAN and TONIZUTOON answer 403 to our client
  but not to the Kotlin harness. Treated as anti-bot; request headers were not tuned to get past it.
- **2026-12-26: ten sources repaired that upstream can no longer read.** All were read live end to end,
  also in the app: VORTEXSCANS and HIVECOMIC (`en/iken.rs`), FLAMECOMICS, DYNASTYSCANS, MANGALIB and
  YAOILIB (`ru/libsocial.rs`), WELOMA, ROCKSMANGA (rewritten: new site), and as pack
  entries HENTAI3 and HANMAN18. Where Kotlin still works (the lists of MANGALIB, DYNASTYSCANS, HANMAN18
  and HENTAI3) the output is identical. Each change is explained in the module.
  Iken titles get hashed ids: upstream stores the site's own numbers, so two sites' titles could
  replace each other in the library.
- An eleventh, MAGUSMANGA, followed the same day (`en/magusmanga.rs`, JSON API of the new website). Chapters
  that have to be bought are listed; opening one says so.
- **MangaLib login** (MANGALIB, YAOILIB): the website keeps its token in local storage, not in a cookie.
  `AuthProvider::storage_key` names the entry; `browser.rs` reads it from the login window. Only a new
  token ends the login, because the website rewrites the rest of the entry on every visit. The token goes
  to the API only. Tested with a made-up login on the real website and a stand-in API, not with an account.
- **2026-12-26: sources from maintained forks.** 13 pack entries (`sources/updates/`) and six parsers: ComicK
  (`all/comick.rs`), MangaBall (`all/mangaball.rs`, one source per language), MangaKatana, MangaK with Comizy
  and ToonTop (`en/mangak.rs`), Asura and Atsumaru; NyxScans and SanaScans joined `en/iken.rs`. All were read
  live from the list to the pages. Where a site changed since the fork was written, the module says so.
  - 13 MangaBall languages are hidden: 11 have no titles, Hebrew and Ukrainian one title without chapters.
  - MangaBall answers HTTP 429 after about 60 requests in a row. Check its languages slowly.
  - Asura can send shuffled pages. None of 28 chapters did on that day, so putting them back is tested offline only.
  - Atsumaru limits how much is read at a time. The fork resets that limit; the port reports it (owner's rule 3).
    Shuffled pages with file names that are no numbers cannot be recognised.
- Left out on purpose: HENTAIENVY (much of it is sexual content about child characters), PHILIASCANS (trap
  for bots and signed image addresses that expire), HUNTERSSCAN (needs an account), MANGAGALAXY (gone).

### Phase 3 progress

- `crates/storage`: SQLite with Kotatsu's table/column names and mappings for manga, tags,
  chapters, history, favourite categories, favourites, bookmarks, sources and source settings.
- Kotatsu `.bk.zip` import handles categories, favourites, history, bookmarks, enabled sources,
  Settings, reader-grid settings and Rustatsu source settings.
- Export writes those sections, an index and enabled sources. Settings offers import and export.
  A settings-section import fixture passes. Export now includes Kotatsu's required tag ids and
  bookmark tag section, and import retains enabled-source timestamps. A complete export/import/
  export round trip of every Kotatsu section passes against a fresh database, with checks for
  Kotatsu's required JSON fields. Scrobbling, statistics and saved filters are preserved as raw
  sections for re-export (scrobbling and statistics are real tables since Phase 7). A real Kotatsu-produced backup
  has not yet been used for the round-trip check.
- CBZ chapter downloads are indexed with Kotatsu-compatible `index.json`; downloaded titles
  and chapters appear in the local library and open in the reader.
### Phase 4 progress

- `crates/app`: Tauri 2 shell, plain HTML/JS UI (no build step): Library (categories),
  History, Sources (filter by language, hide broken), Browse (search, sort, infinite
  scroll), Details (chapters, continue reading, add to library), Reader (webtoon / paged
  LTR / RTL, keyboard, prefetch, progress saved), Settings (Kotatsu backup import/export),
  Downloads, and Downloaded library.
- Images go through the `rimg` protocol so source headers (Referer) are sent. Image bodies
  and MIME types are cached on disk under the app data directory by source and URL.
- Browse now loads source filter options and supports selecting tags and states alongside
  search and sort order, with tag inclusion/exclusion and selection counts respecting each
  parser's declared capabilities. Settings can edit and reset each parser-exposed source setting
  (domain mirror and user agent) in the local database.
- Manga detail chapters now have a persisted background download queue with progress and cancellation;
  unfinished jobs restore as interrupted after restart, with manga/chapter metadata retained
  so they can be retried from the Downloads screen.
- Paged reader has persistent fit-screen, fit-width, fit-height, and original-size controls.
  Each chapter is written as a CBZ archive under the app data `downloads` directory, and a
  Kotatsu-compatible `index.json` records manga and downloaded chapter metadata. Downloaded
  titles and chapters are now listed in a local library view and CBZ chapters open in the reader.
  The queue survives restarts; queued jobs resume as interrupted and can be retried.

### Desktop redesign and reader rebuild (2026-12-25)

- **Webtoon panels were squashed**: the strip was a flex column of fixed height, so the browser
  shrank every page towards 200 px. It is now a block column where height follows width
  (checked live: 1200x13785 renders as 800x9190). In page layout, long images scroll at column
  width instead of being fitted into a sliver.
- Reader: automatic layout (port of `DetectReaderModeUseCase`, plus tags), remembered per title;
  adjustable column width; the next chapter is appended while scrolling; position is kept inside
  a page and while images load; page slider, chapter list, bookmarks, full screen, retry per page.
- New look with light and dark themes and a narrow layout with a bottom bar. Bundled OFL fonts.
- New: search across all sources, "Find on other sources" with progress migration (port of
  `MigrateUseCase`), bookmarks page, category management, pinned/recent sources, translation
  picker, batch downloads, offline reading inside the full chapter list, new-chapter tracker
  (ports of `TrackingRepository` and `CheckNewChaptersUseCase`).
- Bugs fixed on the way: ids rounded by JavaScript (stored rows are repaired at start-up);
  "Continue" never worked because history fields were snake_case; the first status was silently
  applied as a filter while browsing; progress did not advance on pages taller than the window;
  closing the reader dropped the last position; download ids collided after a restart; titles
  with the same name from two sources shared a download folder.

### Phases 5 to 7 finished (2026-12-25)

**Phase 5.** `notify.rs`: Windows notifications for new chapters and finished downloads; a click
opens the page. The app registers its name under `HKCU\Software\Classes\AppUserModelId`.

**Phase 6.** `browser.rs` opens a website in a window of the app. The *user* passes the check or
logs in; the app then takes over the cookies, and the browser's user agent only when a check was
passed. Nothing is solved or faked, and nothing is fetched through that window. The page in it
cannot call app commands or the image proxy, open pop-ups, or leave http/https. Errors carry a
`BrowserHint`, which the UI turns into "Open website" or "Log in". Also: `util/js.rs` (scripts in a
sandboxed interpreter), `util/bitmap.rs` + `redraw_image` (unscrambling), `AuthProvider`,
CUUTRUYEN. 127 disabled sources are listed under "Ask for a browser check".

Tested with a local stand-in site only; the check itself needs the owner. The 21 unported sites
that show a real check were ported on 2026-12-25 without reading them live: MYREADINGMANGA,
BATCAVE, KOMIKZOID, READCOMICSONLINE, ERO18X, MANGAMOINS, MANHWA_ES, MANHWARAW, MANHWALATINO,
HENTAICUBE, TOONFR, MANGAMANA, TRUYENGG, HOTCOMICS, KURONEKO, SHIRO_DOUJIN, MIMIHENTAI, and the
new `engines/wpcomics.rs` with NETTRUYEN, NETTRUYENVIE, NHATTRUYENVN, NETTRUYENHE. **Their only
evidence is offline tests with pages written from the Kotlin selectors**, so expect differences
once a check has been passed. DAYCOMICS shares HotComics' code; its address is gone. Not ported on
purpose: the browser names and random headers some of these parsers send to look like a browser.

Sites that refuse outright, without a check, stay unported: arabshentai, sektekomik,
mangasnosekai, vymanga, hentaiseason, com-x, langgeek, hentaizone, hentaivnx, sadscans, baozimh,
kencomics, yomu, scan-vf, remanga, the MangaPlus API.

**Phase 7.** New crate `crates/services` (no UI, no app state) and one app module per feature:
- Reading time (`stats.rs`), off by default like upstream. A pause of ten minutes ends a session.
- Trackers (`scrobbling.rs`): AniList, MyAnimeList, Kitsu, Shikimori. The user registers their own
  app; Kotatsu's client secrets are not used. Login through the system browser and a loopback
  address (`http://127.0.0.1:47823/callback`). Progress is never lowered automatically.
- Suggestions (`suggestions.rs`), off by default. Asks up to 14 sources in use.
- Discord status (`presence.rs`) through Discord's local socket with the user's application ID.
  Upstream logs in with the account token, which Discord forbids.
- App lock (`lock.rs`): Argon2 password hash; while locked, Rust refuses every command but
  unlocking. Files are not encrypted.
- Sync (`sync.rs`) with a Kotatsu sync server; the password is used once and not stored.
- Migration 6 moves `scrobbling`/`statistics` sections kept from backups into real tables (tried on
  a copy of the owner's library). Tokens are stored unencrypted in `library.db`, are not readable by
  the UI and are left out of backups.

Not verified, because it needs the owner: a real browser check, real tracker/Discord/sync accounts,
clicking a notification.

**2026-12-26, first real checks by the owner.** BATCAVE answers 403 without a check, in a normal
browser too: blocked. READCOMICSONLINE showed a check and the owner passed it, but the app never
received `cf_clearance`, because WebView2 does not list partitioned cookies for an address. Fixed in
`browser.rs` and reproduced with a local stand-in site. On the retry the site no longer refused, but
showed no titles; the owner said to leave it. The app now tells apart "refused although you opened the
website" and "answered, but no titles found".

**2026-12-26, Kotlin and Rust compared on sample pages.** `oracle/sample_check.py` runs the original
parsers and the ports on the same local pages: 347 cases for 20 of the 21 protected sites (all but
READCOMICSONLINE) and CUUTRUYEN's scrambled images. Output, requests and pixels agree apart from the
deviations listed in `samples.py`. Two mistakes were found and fixed: BATCAVE made one request too
many, and MANHWALATINO dated "new" chapters today at midnight instead of a minute ago. This checks the
translation from Kotlin, not whether the real pages still look like that.

### Remaining Kotatsu features (2026-12-26)

All of these were tried in the real app with a temporary library:

- **Library**: "All" tab, every sort order, quick filters, selecting several titles, pinning, adding, hiding and
  reordering categories, list view; history can be sorted, filtered and cleared.
- **Title page**: similar titles, reading time, own name/cover/18+ mark, mark as read, continue from any
  chapter, chapter search, links from authors and genres, deleting downloads.
- **Sources**: every filter a source offers, saved filters, hiding sources, random title, opening links
  (also `kotatsu.app` ones), switching to another address when a source does not answer (off by default).
- **Reader**: colour correction per title, two pages side by side, margin cropping, zoom, automatic
  scrolling (A), page overview (G), saving a page (S), background, information bar.
- **Files**: comics already on this computer (CBZ, ZIP, folders), other folders, automatic backup, storage
  use, downloading new chapters automatically, deleting chapters already read.
- **Network**: proxy, DNS over HTTPS, image services (wsrv.nl, 0ms.dev), clearing cookies.
- **Privacy**: reading without history (always, or for 18+ titles), hiding 18+ titles. Black theme.

Not tried live: switching addresses (offline tests only) and a real proxy server.

Later on 2026-12-26, after the owner tried it: backup import runs in the background with a progress bar and
refuses zip files that are no backup before storing anything; export asks where to save; folder settings
show the full path with "Open folder"; settings pages have clear headings and lines between settings.

Left out on purpose: switching off certificate checks, backup upload to Telegram, one CBZ per title,
translations of the app, custom tap areas and page animations, cropping in the long-strip layout, badges on
covers, a separate source list for suggestions (hidden sources are skipped), manual order of sources.

### Design audit (2026-12-26)

Ten problems found by reading the code and using the app, all fixed and tried in the real app:

- **Reader**: texts are readable on every background; the code is split into `js/reader/*`.
- **Messages** appear above open dialogs. Removing from history can be undone (`restore_history`, like
  upstream's `HistoryDao.recover`).
- **Window** no longer freezes while the library is busy: commands that use it run on other threads.
- **Preferences** (theme, reader, layout per title) moved from the browser storage into the library.
  Backups carry them in the section `rustatsu_app_settings`, which Kotatsu does not know. The layout per
  title uses Kotatsu's `preferences.mode` numbers.
- **Keyboard**: Space selects titles; a page change moves the focus to the new page, and back to the
  opened title on return.
- **Library filter** keeps the covers it already has instead of building all of them again per keystroke.
- **Downloads**: `Queue` with typed states; its file is written when a state changes, not for every page.
- **Tests**: UI tests in `crates/app/ui-tests`. CI runs them and the Kotlin sample comparison; both jobs
  passed on their first run on GitHub (2026-12-26).

### Project page (2026-12-26)

- https://mskstanmay.github.io/Rustatsu/, plain files in `docs/`, served by GitHub Pages from `main`. It has a small working
  reader (`docs/reader.js`), the way over from Kotatsu, features, an honest status list and build steps.
- Screenshots and reader pages use public-domain Japanese picture books (The Met, Open Access; credits in the
  footer), loaded into the real app with a temporary library.
- Screenshots and texts updated after "Ease of use" and "Movement" (search page, heart, categories, Linux and macOS as "prepared, not used yet").
- Checked in Edge at five sizes, in both themes. The build steps were not tried on a clean PC.

### Ease of use (2026-12-26)

- **Search** is a page of its own (also Ctrl+K and `/`): titles of the library first, then the sources, best match first.
  After a misspelled title it asks "Did you mean …?" (`js/match.js`: compares with titles that sources return for the
  beginning of the words). A source gets 20 seconds.
- **First start**: an empty library shows what one can do. The first chapter explains how to turn pages; `?` lists the keys.
- **Continue** names the chapter it opens (on two lines if the name is long, so the page number stays visible), which is the next one after a finished chapter. Adding to the library is one click
  while there is one category, and can be undone.
- **Errors** say in plain words what is wrong with a website; the technical text is folded away.
- **Sources** begins with a few good ones. **Settings** can be searched. Titles and sources have a link back.
- **Downloads** run in the order they were added and go on by themselves after a restart (as in Kotatsu).
- The window opens where it was, in the size it had (`window.rs`).

### Movement (2026-12-26)

Ten animations the owner asked for, in `js/motion.js` and the last part of `style.css`. They answer what the user does, and none of
them runs when the system asks for less motion.

- **Switches** (settings) squash their knob; the mark of the **current tab** glides; **menus** unfold from their button.
- **Hold to delete**: most buttons that delete at once are kept pressed for 0.8 seconds (`holdButton`). A short press explains; the
  keyboard and screen readers get the question as before. Entries of menus still ask.
- **Skeletons** hold the places of titles and chapters; a cover shimmers until its picture is there.
- **Progress**: "Check now" becomes the progress bar, the download button of a chapter a ring and then the check mark
  (`download_jobs` names title and chapter for this).
- The **search field** of the library and the sources is rolled up in its icon.
- **Dragging**: a cover onto another category moves it there (from "All" it is added); categories are ordered by their grip.
- **Pulling** at the top checks for new chapters (Updates), loads a source again, or opens the previous chapter (column).
- The **heart** of "Add to library" fills like a glass.

### Linux and macOS (2026-12-26)

- Changed: notifications per system (`notify.rs`; a click opens the title on Linux, on macOS it only shows the app), start with
  NVIDIA's driver on Linux (`prepare_webkit`), cutting off page borders without `object-view-box`, file names of at
  most 255 bytes, Discord from Flatpak or Snap, going back with the keyboard and mouse, plain http websites on macOS (`Info.plist`).
- **Smoke test** `ui-tests/smoke/run.mjs`: uses the real app on all three systems (CI job `check`, with screenshots).
- **Packages** `.deb`, `.AppImage`, `.dmg`: workflow `packages.yml`, started by hand. macOS 14 or later, because the proxy setting
  needs it there. Not signed by a registered developer.
- Known limits: WebKitGTK cannot keep the screen on, so the setting is hidden there.

### Updates (2026-12-26)

- `update.rs` asks GitHub for the newest release at every start and every six hours (setting `auto_update`, on by default), downloads
  `Rustatsu.exe`, compares its SHA-256 with the one GitHub gives, starts it once with `--version`, and swaps the files. It is
  used from the next start, or after "Restart to update" in the navigation. The old file is deleted then.
- Nothing changes if the file is damaged, does not start (Smart App Control, virus scanner) or is another version than it says.
- Only for the published Windows file: builds of one's own (`rustatsu-app.exe`), Linux and macOS are left alone.
- Whoever can publish releases on GitHub decides what runs on the computers of all users: there is no signature besides GitHub's.
- Kotatsu only offered the new file for download.

### Known gaps carried forward


- The WebView2 `0x800700AA` startup failure was isolated to the old default profile. The main
  window now uses a dedicated persistent profile under Local AppData. A 25-second smoke launch
  outside the filesystem sandbox booted the UI, entered MangaPill browse, returned 50 titles and
  fetched cover images; `taskkill /PID <id> /T /F` stopped only its process tree. Visual checks
  are now done over the WebView2 DevTools protocol (AGENTS.md section 6).
- Absolute dates are read as UTC (like the oracle), "today" as local midnight. West of UTC a chapter
  can show the day before.
- Cookie jar persists in the app data directory and takes over cookies from the browser window.
- Madara descriptions differ in whitespace from upstream (Jsoup pretty-prints `html()`).
- `Locale.getDisplayName` is a JVM-generated table (`util/locale.rs`) covering MangaDex
  languages; extend it as sources need.

## Porting a source

1. Read the Kotlin parser and copy its structure; keep upstream's source `name` unchanged.
2. Keep behavior identical unless it is clearly a bug; comment every deliberate deviation.
3. Never hold `scraper::Html` across an `.await`: fetch, then parse in a sync helper.
4. Add offline tests with captured HTML/JSON fixtures.
5. Verify live with `oracle/compare.sh` for `list`, `details`, `pages` and `filters`.

### Active desktop completion goal

Current order: maximize reliable end-to-end manga access through correct sources, complete the
desktop app, then expand source coverage. Seventy-two sampled readable sources is a progress
marker, not a cap.
Android is excluded. Registered count or domain reachability alone does not prove a source works.

The liveness-filtered packs currently load 645 sources. Fifty of 64 checked general-manga and
comics candidates and 22 of 31 additional HENTAI candidates passed list/details/pages checks.
List, details and pages matched Kotlin for six live sources across the Madara, MangaReader and
ZeistManga engines. Desktop browse now boots and loads live titles with cover images. Next,
finish visual desktop flow checks, test a real Kotatsu backup, and expand real source coverage;
72 is a progress marker, not a cap.

## Status history

Moved from AGENTS.md on 2026-12-19 (newest first).

2026-12-18: PizzaReader (8) and FoolSlide (9) added, 662 sources loaded; parsers crate tests (48)
and workspace clippy pass. 9 more sources verified readable, FoolSlide matches the oracle. See ROADMAP Phase 2.

Verified 2026-12-16: `cargo test --workspace` passes 70 tests, workspace clippy with
`-D warnings` is clean, and `cargo fmt --all` is clean. Sources loaded: 645 (2 bespoke,
402 Madara, 194 MangaReader, 23 ZeistManga, 24 OneManga). `MSYPUBLISHER` remains skipped for
an upstream invalid selector.

Liveness audit: 764 unique domains checked with ordinary HTTPS GETs. 140 domains had no DNS
records on both the HTTPS pass and independent DNS recheck; one additional homepage returned
404. Their configured sources were removed from generated packs via
`crates/parsers/sources/excluded-domains.txt`. Four transient DNS failures recovered and were
kept. Challenge-blocked, timed-out, TLS-failing and other server-error sources remain listed;
they are not confirmed permanently dead. Full results are in `reports/`.

The parser listing sweep found 98 of 416 reachable-domain candidates with titles. A follow-up
checked 64 general-manga/comics sources through list, details and pages; 50 passed. The Kotlin
oracle matched list/details/pages exactly for four live sources across Madara, MangaReader and
ZeistManga. See `reports/source-health-2026-12-16.md`; the JSON and CSV lists next to it
hold the evidence. The raw oracle outputs were deleted on 2026-12-26.

An additional 31 listed, non-broken HENTAI sources were checked through list/details/pages;
22 passed. The point-in-time readable sample set is now 72 across all content types. TOONIZY
and KANZENIN also match Kotlin on list/details/pages, bringing oracle-verified live sources to
six. TSUNDOKU's first listed chapter downloaded five genuine JPEG/PNG images with the CLI.

Desktop smoke update (2026-12-16): the default WebView2 profile produced `0x800700AA`. The
main window now uses a dedicated persistent profile under Local AppData. A clean 25-second
PowerShell launch outside the filesystem sandbox reached `#/browse/MANGAPILL`, loaded 50 titles,
and fetched cover images without logged UI errors; `taskkill /PID <id> /T /F` stopped its own
process tree. The sandbox cannot create a new profile under Local AppData, so app smoke launches
need filesystem escalation here. Computer Use still reports `native pipe is unavailable` after
retry/reset; visual checks of details, reader, downloads and settings remain incomplete.

Backup export/import/export now round-trips every Kotatsu backup section in a fresh SQLite
database. Export includes required tag ids and bookmark tags; source timestamps survive import.
Scrobbling, statistics and saved filters are preserved as raw sections for re-export but are not
active app features. Testing with a real Kotatsu-produced backup remains. See
`crates/storage/src/backup.rs` and `reports/desktop-final.stdout.log`.

### Active desktop completion goal (former AGENTS.md copy)

Current order: maximize reliable manga access through correct sources; complete the desktop app;
then expand source coverage. The 72-source figure is a progress marker, not a cap. Android is
excluded from the active goal. Work remains in progress.

ZeistManga and OneManga converters and engines are wired. Liveness filtering excludes dead
domains; offline parser fixtures pass. Seventy-two sampled sources pass list/details/pages checks
across all content types, and six match Kotlin on those operations. Desktop startup and browse
were verified by logs; the native Computer Use pipe still blocks visual navigation. Next verify
details, reading, downloads and backup UI flows, then test a real Kotatsu backup and expand source
coverage. Android remains out of scope.
