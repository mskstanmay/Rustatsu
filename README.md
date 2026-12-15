# Rustatsu

A Rust port of [Kotatsu](https://github.com/KotatsuApp/Kotatsu), the discontinued open-source
Android manga reader, and its source library
[kotatsu-parsers](https://github.com/KotatsuApp/kotatsu-parsers). The target is a desktop
application first; see [ROADMAP.md](ROADMAP.md) for the plan and current status.

## Workspace

| Crate | What it is | Ported from |
|---|---|---|
| `crates/model` | Manga, chapter, page, tag, filter types; Kotatsu-compatible ids | `parsers/model`, `generateUid` |
| `crates/net` | Shared HTTP client, cookies, per-source headers, Cloudflare / 429 detection | `OkHttpWebClient`, `CommonHeadersInterceptor`, `CloudFlareHelper` |
| `crates/parsers` | `MangaParser` trait, host context, helpers, sources, registry | `MangaParser`, `MangaLoaderContext`, `AbstractMangaParser`, `util/*`, `site/*` |
| `crates/parsers/src/engines` + `sources/*.toml` | Template engines (Madara) and their data-driven sources | `site/madara/*` |
| `crates/storage` | SQLite library (Kotatsu table/column names) + Kotatsu backup import | Room entities, `BackupRepository` |
| `crates/app` | Desktop app (Tauri 2, plain HTML/JS UI) | `app/` UI |
| `crates/cli` | `rustatsu` command-line client | — |
| `crates/kt2toml` | Converts upstream template subclasses into TOML source packs | — |
| `crates/oracle-diff` | Compares Rust output with the Kotlin oracle | — |
| `oracle/` | JVM harness that runs the original Kotlin parsers | test `MangaLoaderContextMock` |

### Compatibility guarantees

- **Ids** (`generate_uid`) are bit-for-bit identical to Kotatsu's, so existing databases and
  backups map onto the same manga, chapters and pages. Covered by tests with JVM-computed values.
- **JSON** field names (camelCase) and enum names (`POPULARITY_ASC`, ...) match the Kotlin model.
- **Source names** (`MANGADEX`, `MANGAPILL`, ...) match upstream's `MangaParserSource` names.

## Running the desktop app

```sh
cargo run -p rustatsu-app          # needs WebView2 (built into Windows 11); Linux: webkit2gtk
```

The library database lives in the OS app-data folder (`org.rustatsu.app/library.db`).
Kotatsu users can import a `.bk.zip` backup under Settings.

## Regenerating source packs

```sh
cargo run -p rustatsu-kt2toml -- --parsers ../kotatsu-parsers --engine madara
```

## Using the CLI

```sh
cargo run -p rustatsu-cli -- sources
cargo run -p rustatsu-cli -- list mangapill --query frieren
cargo run -p rustatsu-cli -- details mangapill /manga/5035/sousou-no-frieren
cargo run -p rustatsu-cli -- pages mangapill /chapters/5035-10001000/sousou-no-frieren-chapter-1
cargo run -p rustatsu-cli -- download mangapill /manga/5035/sousou-no-frieren --chapter 1,2 --out out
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

## Development

```sh
cargo test --workspace          # offline unit tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

Rules for porting a source are in [ROADMAP.md](ROADMAP.md#porting-a-source).

## License

GPL-3.0-or-later, like Kotatsu and kotatsu-parsers, from which this code is derived.
See [LICENSE](LICENSE).
