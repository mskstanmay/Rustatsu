# Source health and parser verification — 2026-12-16

## Domain and parser checks

- 764 unique domains received a normal HTTPS GET. The full response inventory is
  `site-liveness-2026-12-16.json`; the independent DNS retry is
  `site-liveness-dns-recheck-2026-12-16.json`.
- 140 domains failed DNS on both checks, and one additional homepage returned HTTP 404. Their
  source entries are excluded from generated packs using
  `../crates/parsers/sources/excluded-domains.txt`.
- Four first-pass DNS failures recovered and remain included. Challenge-blocked domains,
  timeouts, TLS errors and other server errors were retained because those results do not prove
  that a source is permanently gone.
- 416 current, non-broken sources had a domain that returned HTTP success or redirect. A normal
  parser listing returned titles for 98; 209 returned an empty list, 107 errored and two timed
  out. Details are in `source-list-checks-2026-12-16.json`.

## Readable source set

The follow-up check exercised list, details and pages on 64 general-manga or comics sources that
returned listings. It counted a source as readable only when at least one of the first three
listed titles returned chapter details and at least one of the first two chapters returned page
URLs. **50 sources passed**: 47 categorized as MANGA and three categorized as COMICS. The other
14 currently fail at details/pages or expose no readable chapters. The exact sample manga and
chapter URLs, chapter counts and page counts are in
`readable-manga-samples-2026-12-16.csv`; all per-source outcomes are in
`manga-source-reading-checks-2026-12-16.json`.

This is a point-in-time check, not a permanent availability claim. It uses each parser's normal
requests and does not solve browser challenges.

## Additional content-type sweep

An additional 31 listed, non-broken sources categorized as `HENTAI` upstream were checked with
the same list/details/pages path (`additional-source-candidates-2026-12-16.txt` and
`additional-source-reading-checks-2026-12-16.json`). **22 were readable**, seven failed during
details or pages, and two had no readable chapter. Across both sweeps, **72 sources passed**:
50 MANGA/COMICS and 22 HENTAI. This is a verified sample set, not a cap on source coverage.
The nine unsuccessful candidates remain registered; their errors include HTTP 403, missing
images, invalid JSON, and missing chapters. No challenge was bypassed.

The CLI downloaded the five pages of TSUNDOKU's first listed chapter. File signatures confirm
three JPEG and two PNG images. This verifies image bytes beyond parsed page URLs for that sample.

## Kotlin oracle parity

The following live sources matched the pinned Kotlin parser on list, details and pages:

- TSUNDOKU (MangaReader, Portuguese): 50 list items, 17 chapters, 5 pages.
- ASIALOTUSS (MangaReader, Spanish): 20 list items, 20 chapters, 16 pages.
- DATGARSCANLATION (ZeistManga, Spanish): 21 list items, 149 chapters, 6 pages.
- MANGAWOW (Madara, Turkish): 18 list items, 460 chapters, 23 pages.
- TOONIZY (Madara, English): 24 list items, 139 chapters, 38 pages. The existing Madara
  description-whitespace ignore was used for details.
- KANZENIN (MangaReader, Indonesian): 27 list items, 44 chapters, 16 pages.

The paired Kotlin and Rust JSON files are stored in this directory. Madara details are compared
with the existing description-whitespace ignore noted in the roadmap.
