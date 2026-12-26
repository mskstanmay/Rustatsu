# Rustatsu

Project page: <https://mskstanmay.github.io/Rustatsu/>

A Rust port of [Kotatsu](https://github.com/KotatsuApp/Kotatsu), the discontinued open-source
Android manga reader, and its source library
[kotatsu-parsers](https://github.com/KotatsuApp/kotatsu-parsers). The target is a desktop
application first; see [ROADMAP.md](ROADMAP.md) for the plan and current status.

## Workspace

| Crate | What it is | Ported from |
|---|---|---|
| `crates/model` | Manga, chapter, page, tag, filter types; Kotatsu-compatible ids | `parsers/model`, `generateUid` |
| `crates/net` | Shared HTTP client, persistent app cookie store, per-source headers, Cloudflare / 429 detection | `OkHttpWebClient`, `CommonHeadersInterceptor`, `CloudFlareHelper` |
| `crates/parsers` | `MangaParser` trait, host context, helpers, sources, registry | `MangaParser`, `MangaLoaderContext`, `AbstractMangaParser`, `util/*`, `site/*` |
| `crates/parsers/src/engines` + `sources/*.toml` | Template engines (Madara, MangaReader, ZeistManga and eleven more) and their data-driven sources | matching upstream templates |
| `crates/storage` | SQLite library (Kotatsu table/column names) + Kotatsu backup import/export | Room entities, `BackupRepository` |
| `crates/services` | Reading trackers, sync server client, Discord status | `scrobbling/*`, `sync/*` |
| `crates/app` | Desktop app (Tauri 2, plain HTML/JS UI) | `app/` UI |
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

```sh
cargo run -p rustatsu-app          # needs WebView2 (built into Windows 11); Linux: webkit2gtk
```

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
