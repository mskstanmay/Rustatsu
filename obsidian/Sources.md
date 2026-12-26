---
project: Rustatsu
type: sources
updated: 2026-12-26
tags: [rustatsu, sources]
---

# Sources

Back to [[Rustatsu Progress]]

## Result of the 2026-12-19 check

| | Sources |
|---|---|
| Registered | 662 |
| **Enabled (readable)** | **83** |
| Disabled | 579 |

| Why disabled | Count |
|---|---|
| Dead (no DNS, connection/TLS failure, 404, server error, no titles) | 421 |
| Anti-bot (Cloudflare, 403) — wait for Phase 6 webview | 96 |
| Site changed (HTTP 400/405; Kotlin fails the same way) | 33 |
| Details or pages fail — compare with Kotlin, may be porting bugs | 24 |
| No readable chapter | 4 |
| Other (HTTP 456) | 1 |

> [!info] How it works
> `crates/parsers/sources/disabled-sources.txt` holds one `NAME  # reason` per line.
> The app hides those sources. `rustatsu sources --all` still lists them for re-checks, and
> saved library entries still open. Remove a line to re-enable a source.

- [x] Pass 1: all 662 sources, 45 s timeout → 82 readable
- [x] Pass 2: re-test the 580 failures, 90 s timeout → 1 more (MANGAKIMI)
- [x] Spot-check failures against Kotlin: 405/400 and empty-list samples fail upstream too
- [x] Write the disabled list and rebuild

## 2026-12-26: eleven sources repaired

771 registered, **172 enabled**, 599 disabled. 127 of the disabled ones can be tried in the app after a browser check.

| Source | What had changed on the site |
|---|---|
| VORTEXSCANS, HIVECOMIC | List without author and description, reader without embedded data |
| FLAMECOMICS | Text novels in the list |
| DYNASTYSCANS | Page list has objects instead of addresses |
| MANGALIB, YAOILIB | Descriptions as documents, genre lists moved |
| WELOMA | Image addresses hidden in another attribute |
| ROCKSMANGA | Entirely new site |
| HENTAI3 | Cover link |
| HANMAN18 | Spaces in the page list |
| MAGUSMANGA | Entirely new site |

Left out on purpose: HENTAIENVY (sexual content about child characters), PHILIASCANS (trap for bots), HUNTERSSCAN (needs an account).

## 2026-12-25: remaining sources ported

760 registered, 161 enabled at that time.

| 413 unregistered, non-broken sources, run in Kotlin | Count |
|---|---|
| Work (75 ported now, MANGAPILL before, 2 left out) | 78 |
| Dead | 183 |
| Blocked: 403, login, JavaScript (Phase 6) | 66 |
| Site changed, Kotlin fails too | 86 |

New engines: Guya (4), Liliana (2), FuzzyDoodle (2), Manga18 (3), Gattsu (3), Gallery (3),
GalleryAdults (5). CUUTRUYEN (scrambled images) followed the same day. The 21 sites
that show a browser check are ported too (WpComics engine and others), but only tested offline.
Left out: EXHENTAI (on purpose).
Another 374 upstream sources are marked broken by their authors.

<!-- earlier sweep, kept for history -->
## Engine sweep of 2026-12-18 (history)

Kotlin oracle list sweep, 2026-12-18. Count is sources returning titles out of sources checked.

| Engine | Working | Note |
|---|---|---|
| GalleryAdults | 8/13 | Hentai; each site needs its own port |
| Manga18 | 4/5 | |
| Guya | 4/4 | |
| Liliana | 3/6 | |
| Gattsu | 3/4 | |
| Gallery | 3/3 | |
| KeyoApp | 2/9 | |
| FuzzyDoodle | 2/3 | |
| HotComics, Toomics | 0 | 403 anti-bot |
| MadTheme | 0/11 | Dead or blocked |
