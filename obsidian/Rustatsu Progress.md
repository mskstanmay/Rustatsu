---
project: Rustatsu
type: progress
updated: 2026-12-26
overall: 98
tags: [rustatsu, progress]
---

# Rustatsu progress

Rust port of the Kotatsu manga reader and its kotatsu-parsers library. Desktop app first
(Tauri 2); Android is out of scope for now.

> [!summary] At a glance
> - **Overall, phases 0–7:** ~98% (estimate); what is left needs real websites and accounts
> - **Sources ported:** 771 of 1,261 upstream, plus 58 from forks and newer sites; nearly all the rest are dead, blocked or broken upstream
> - **Sources enabled:** 223 verified readable; 606 disabled with reasons, 126 of them can be tried after a browser check, see [[Sources]]
> - **Exact match with the original Kotlin:** 7 sources
> - **Tests:** 274 workspace tests, 16 UI tests and 347 sample-page comparisons with Kotlin pass; clippy clean

## Phases

| Phase | Done | Notes |
|---|---|---|
| 0 Foundations | 100% | |
| 1 Parser runtime, CLI, oracle | 100% | MangaDex blocked by anti-bot (upstream fails the same way) |
| 2 Template engines | 100% | 14 engines + 55 site files; every source that works in Kotlin except EXHENTAI, plus 11 that upstream can no longer read |
| 3 Storage | 100% | Kotatsu backup round-trips; a real one was imported |
| 4 Desktop app | 100% | Redesigned; the remaining Kotatsu features are in, see the log |
| 5 Downloads + tracker | 100% | With Windows notifications |
| 6 Hard sources (webview, anti-bot) | ~85% | Browser window, scripts, unscrambling, logins built; one real check passed; 21 protected sites match Kotlin on sample pages but were never read live |
| 7 Extras | ~95% | All six built; not yet tried with real accounts |
| 8 Android | — | Out of scope |

```mermaid
pie title Phases 0–7 (estimated completion)
    "Done" : 98
    "Remaining" : 2
```

## Now

- [x] Re-check every source end to end and disable the ones that fail → [[Sources]]
- [x] Rebuild, run tests, update the source counts here
- [x] Compare the details/pages failures with Kotlin: 3 fixed, 5 blocked, the rest fail in Kotlin too

## Next

- [x] Port Manga18 (4 working sites)
- [x] Port Guya (4)
- [x] Port Liliana (2)
- [x] Port GalleryAdults (5 plus IMHENTAI, hentai, each site needs its own port)
- [x] Check desktop details, reader, downloads and settings screens by eye
- [x] Import a real Kotatsu backup
- [x] Phase 5: new-chapter tracker
- [x] Phase 6: webview flow for anti-bot sources
- [x] Phase 7: statistics, trackers, suggestions, Discord, app lock, sync
- [x] Compare the protected-site ports with Kotlin on sample pages
- [x] Repair sources that are broken upstream too (11)
- [x] Remaining Kotatsu features: library, filters, reader, own comics, network, privacy
- [x] MangaLib login
- [ ] Owner: open one more protected site (MangaMana or KomikZoid), then compare the ports with the real pages
- [ ] Owner: move the library back
- [ ] Owner: try real tracker, sync and Discord accounts

## Log

- **2026-12-26**: Easier to use: search page with "Did you mean", first-start page, Continue names the next chapter, plain error messages, searchable settings, downloads in order, and ten animations. Prepared for Linux and macOS with a smoke test and packages; not run there yet.
- **2026-12-26**: Project page on GitHub Pages: https://mskstanmay.github.io/Rustatsu/ (files in `docs/`).
- **2026-12-26**: Design audit: ten findings fixed (reader text colours, messages over dialogs, undo for history, window freezes, preferences in backups, keyboard use, library filter, download queue, reader split into modules, UI tests and CI). Details in ROADMAP.md.
- **2026-12-26**: Added the rest of Kotatsu's features (library sorting and selection, all filters, reader colours and two pages, own comics, automatic backup, proxy and DNS, reading without history) and the MangaLib login. MagusToon works again. What was left out on purpose is listed in ROADMAP.md.
- **2026-12-26**: Repaired ten sources upstream can no longer read: VortexScans, HiveComic, FlameComics, DynastyScans, MangaLib, SlashLib, Weloma, RocksManga, 3Hentai, Hanman18. The app now accepts a passed Cloudflare check (partitioned cookie), explains refusals and empty lists better, and fills short result pages by itself. Kotlin and Rust agree on 347 sample cases.
- **2026-12-25**: Ported the 21 sites that ask for a browser check (new WpComics engine, 9 site files, 6 Madara variants) plus DayComics, whose address is gone. Offline tests only: no live page was read.
- **2026-12-25**: Finished phases 5, 6 and 7. New: notifications, browser window for website checks and logins, CUUTRUYEN, reading time, trackers, suggestions, Discord status, app lock, sync. The window no longer opens taller than the screen.
- **2026-12-25**: Ported 75 more sources (7 new engines, 31 site files); each was read live and compared with Kotlin. Fixed `<noscript>` parsing, scoped selectors and lenient reader JSON for every engine. Not ported: CUUTRUYEN (scrambled images), EXHENTAI (on purpose).
- **2026-12-19**: Checked all 662 sources twice (45 s, then 90 s timeout). 83 work; 579 disabled with reasons in `crates/parsers/sources/disabled-sources.txt`. The app now lists only working sources; the code stays, so anti-bot ones can come back after Phase 6. Trimmed AGENTS.md and added the `port-engine` skill.
- **2026-12-18**: Ported PizzaReader (8 sources, 6 working) and FoolSlide (9 sources). FoolSlide matches the original Kotlin on list, details and pages. Fixed two upstream PizzaReader bugs: it dropped page 1 and made "[]" an alternative title.
- **2026-12-16**: 72 sources verified readable, Kotatsu backup round-trip done, desktop app boots and browses MangaPill.
