# Rustatsu

Project page: <https://mskstanmay.github.io/Rustatsu/>

A Rust port of [Kotatsu](https://github.com/KotatsuApp/Kotatsu), the discontinued open-source
Android manga reader, and its source library
[kotatsu-parsers](https://github.com/KotatsuApp/kotatsu-parsers). It runs on Windows
and Android; see [ROADMAP.md](ROADMAP.md) for the plan and current status.

## Workspace

| Crate | What it is | Ported from |
|---|---|---|
| `crates/model` | Manga, chapter, page, tag, filter types; Kotatsu-compatible ids | `parsers/model`, `generateUid` |
| `crates/net` | Shared HTTP client, persistent app cookie store, per-source headers, Cloudflare / 429 detection | `OkHttpWebClient`, `CommonHeadersInterceptor`, `CloudFlareHelper` |
| `crates/parsers` | `MangaParser` trait, host context, helpers, sources, registry | `MangaParser`, `MangaLoaderContext`, `AbstractMangaParser`, `util/*`, `site/*` |
| `crates/parsers/src/engines` + `sources/*.toml` | Template engines (Madara, MangaReader, ZeistManga and eleven more) and their data-driven sources | matching upstream templates |
| `crates/storage` | SQLite library (Kotatsu table/column names) + Kotatsu backup import/export | Room entities, `BackupRepository` |
| `crates/services` | Reading trackers, sync server client, Discord status | `scrobbling/*`, `sync/*` |
| `crates/app` | Desktop and Android app (Tauri 2, plain HTML/JS UI) | `app/` UI |
| `crates/cli` | `rustatsu` command-line client | — |
| `crates/kt2toml` | Converts upstream template subclasses into TOML source packs | — |
| `crates/oracle-diff` | Compares Rust output with the Kotlin oracle | — |
| `oracle/` | JVM harness that runs the original Kotlin parsers | test `MangaLoaderContextMock` |
| `docs/` | Project page (GitHub Pages) | — |

### Compatibility guarantees

- **Ids** (`generate_uid`) are bit-for-bit identical to Kotatsu's, so existing databases and
  backups map onto the same manga, chapters and pages. Covered by tests with JVM-computed values.
- **JSON** field names (camelCase) and enum names (`POPULARITY_ASC`, ...) match the Kotlin model.
- **Source names** (`MANGADEX`, `MANGAPILL`, ...) match upstream's `MangaParserSource` names.

## Download (Windows)

Get `Rustatsu.exe` from the [latest release](https://github.com/mskstanmay/Rustatsu/releases/latest) and open it; there is nothing to install. The file is
not signed, so Windows says "Windows protected your PC" the first time: choose "More info", then "Run anyway". Only do this
with a file from that page; its SHA-256 checksum is listed there. If Smart App Control is on, Windows may block the app completely.

The app updates itself from the releases here (Settings > General > New versions; can be switched off). Builds of your own are not replaced.

## Download (Android)

Get `Rustatsu.apk` from the [latest release](https://github.com/mskstanmay/Rustatsu/releases/latest) and open it on the phone. It needs Android 7 or later
and a 64-bit ARM processor. This version is new: website checks and logins, downloads in the background and notices about new chapters are missing.

## Running the desktop app

From PowerShell, build the current desktop app and launch the resulting executable:

```powershell
$env:CARGO_HOME = 'T:\Software\Rust\cargo'
$env:RUSTUP_HOME = 'T:\Software\Rust\rustup'
$env:PATH = 'T:\Software\Rust\cargo\bin;' + $env:PATH
cargo build -p rustatsu-app
$app = Start-Process -PassThru .\target\debug\rustatsu-app.exe
```

When you are done, stop the app and its WebView2 child processes with:

```powershell
taskkill /PID $app.Id /T /F
```

The executable is `target\debug\rustatsu-app.exe`; building refreshes it from the current
workspace. For a direct Cargo launch instead, use `cargo run -p rustatsu-app`.

Windows 11 already has the browser component the app needs (WebView2).

### Linux and macOS

`cargo run -p rustatsu-app` works the same way there. Linux needs a few libraries first; on Debian and Ubuntu:

```sh
sudo apt install build-essential libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev
```

macOS needs version 14 or later and the command line tools (`xcode-select --install`).

The workflow "Packages" on GitHub (Actions > Packages > Run workflow) builds a `.deb` and an `.AppImage` for Linux and
a `.dmg` for macOS, and attaches them to its run. The macOS app is not signed by a registered developer, so macOS
refuses it at first: allow it under System Settings > Privacy & Security.

`node crates/app/ui-tests/smoke/run.mjs` starts the debug build with a temporary library and uses it a little. GitHub
does this on all three systems.

GitHub had not run any of this on Linux or macOS yet on 2026-12-26; so far the app has only been used on Windows 11.

### Finding your way

- An empty library shows how to begin: search, browse the sources, import a Kotatsu backup, or add comics from this computer.
- `Ctrl K` or `/` opens the search over all sources. It suggests the right spelling when a title is misspelled, and opens
  the address of a title when you paste one.
- `?` lists the keys, in the reader too.
- Drag a cover onto a category to move it there. From "All" it is added to the category.
- Most buttons that delete something at once have to be held down for a moment.
- At the top of a page, scroll further up to pull: this checks for new chapters (Updates), loads a source again, or
  opens the previous chapter (long strip in the reader).

### Where things are

The library database and persistent HTTP cookie store live in the OS app-data folder
(`org.rustatsu.app`). Downloaded CBZ chapters are indexed there and appear under Downloaded
library. Kotatsu users can import or export a `.bk.zip` backup under Settings.

Optional features, all off until you set them up:

- **Settings > Accounts**: reading trackers (AniList, MyAnimeList, Shikimori need a free app
  registration of your own; Kitsu takes name and password), a Kotatsu sync server, Discord status.
- **Settings > General > Privacy**: reading time, reading without history, and a password asked for at launch. The password keeps
  others out of the app; it does not encrypt the files.
- **Settings > Sources and network**: proxy, DNS over HTTPS, image services, switching addresses.
- **Settings > Files and backup**: folders with your own comics, automatic backup.
- **Sources > Suggestions**: titles from the genres you read.
- Sources under "Ask for a browser check" open their website in a window first. You pass the check
  or log in there; some sites may refuse the app even then.

## Regenerating source packs

```sh
cargo run -p rustatsu-kt2toml -- --parsers ../kotatsu-parsers --engine madara --exclude-domains crates/parsers/sources/excluded-domains.txt
cargo run -p rustatsu-kt2toml -- --parsers ../kotatsu-parsers --engine mangareader --exclude-domains crates/parsers/sources/excluded-domains.txt
cargo run -p rustatsu-kt2toml -- --parsers ../kotatsu-parsers --engine zeistmanga --exclude-domains crates/parsers/sources/excluded-domains.txt
cargo run -p rustatsu-kt2toml -- --parsers ../kotatsu-parsers --engine onemanga --exclude-domains crates/parsers/sources/excluded-domains.txt
```

## Using the CLI

```sh
cargo run -p rustatsu-cli -- sources
cargo run -p rustatsu-cli -- check-sites  # domain reachability; challenge pages are not solved
cargo run -p rustatsu-cli -- check-lists reports/live-domain-source-candidates.txt --concurrency 12 --timeout 10
cargo run -p rustatsu-cli -- check-reading reports/manga-source-candidates.txt --concurrency 4 --timeout 12
cargo run -p rustatsu-cli -- list mangapill --query frieren
cargo run -p rustatsu-cli -- details mangapill /manga/5035/sousou-no-frieren
cargo run -p rustatsu-cli -- pages mangapill /chapters/5035-10001000/sousou-no-frieren-chapter-1
cargo run -p rustatsu-cli -- download mangapill /manga/5035/sousou-no-frieren --chapter 1,2 --out out
cargo run -p rustatsu-cli -- image mangapill <page-image-url> page.png   # as the reader shows it
cargo run -p rustatsu-cli -- --json details mangapill /manga/2/one-piece   # machine-readable
```

On Windows Git Bash, prefix commands that take `/manga/...` arguments with `MSYS_NO_PATHCONV=1`,
or pass absolute URLs; otherwise MSYS rewrites them into file paths.

## Differential testing against upstream (the oracle)

`oracle/` builds the **original Kotlin parsers** (the exact commit pinned by Kotatsu 9.4.1) into a
small CLI that prints the same JSON as `rustatsu --json`. `oracle/compare.sh` runs a command
through both and diffs the results:

```sh
(cd oracle && ./gradlew installDist)        # needs JDK 21; Gradle wrapper included
oracle/compare.sh list mangapill
oracle/compare.sh details mangapill /manga/2/one-piece
oracle/compare.sh pages mangapill /chapters/5035-10001000/sousou-no-frieren-chapter-1
DIFF_ARGS="--ignore uploadDate" oracle/compare.sh details <source> <url>
```

The diff compares numbers numerically and treats fields that are `Set<...>` in Kotlin
(`tags`, `authors`, `altTitles`, `available*`) as unordered; everything else must match exactly.

For sites that cannot be read directly, `python oracle/sample_check.py` gives both sides the same
local sample pages (`oracle/samples.py`) and compares output, requests and page images.

## Development

```sh
cargo test --workspace          # offline unit tests
node --test "crates/app/ui-tests/*.test.mjs"   # UI tests, Node 22 or newer, nothing to install
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

Rules for porting a source are in [ROADMAP.md](ROADMAP.md#porting-a-source).

## License

GPL-3.0-or-later, like Kotatsu and kotatsu-parsers, from which this code is derived.
See [LICENSE](LICENSE).
