---
name: port-engine
description: Checklist for porting one kotatsu-parsers template engine (site/<engine>/) to Rustatsu - engine module, kt2toml spec, registry wiring, fixture tests, live and oracle checks, docs. Use when asked to port an engine or a batch of template-based sources.
---

# Port one template engine

Follow AGENTS.md rules (no concurrent cargo, no anti-bot bypass, comment deviations).
Shell setup for Git Bash:
`export PATH="/t/Software/Rust/cargo/bin:$PATH" CARGO_HOME='T:\Software\Rust\cargo' RUSTUP_HOME='T:\Software\Rust\rustup'`

## 1. Pick and read

- Upstream: `../kotatsu-parsers/src/main/kotlin/org/koitharu/kotatsu/parsers/site/<engine>/`.
  Read `<Engine>Parser.kt` and `wc -l` the subclasses. Subclasses that only override
  `val`s become pack entries; ones that override functions need a hand port.
- Check liveness first with the Kotlin oracle: `./kt.sh list <SOURCE>` (scratchpad helper,
  classpath `oracle/build/install/rustatsu-oracle/lib/*`) or `oracle/compare.sh list`.
  Do not port engines whose sources are all dead or 403.

## 2. Engine module `crates/parsers/src/engines/<engine>.rs`

Copy the shape of `foolslide.rs` (HTML, paged) or `pizzareader.rs` (JSON API):
- Module doc names the upstream file.
- `<Engine>Config`: `#[serde(default, deny_unknown_fields)]`, one field per overridable
  property (snake_case), `page_size` if the constructor takes one, and
  `pub origin: Option<String>` (kt2toml writes it). `Default` = upstream defaults.
- `impl Engine`: `validate` calls `try_selector` on every data-driven selector; `create`
  builds `ParserBase::new(ctx, source, domains)`, `PagedState::with_first_page(..)` and
  `DateFormat::new(pattern, &def.locale)`.
- Fetch in the async method, parse in a sync helper (`scraper::Html` is not `Send`).
- Helpers: `Document::from_response`, `select_first_or_err`, `attr_as_relative_url`,
  `src()`, `ChaptersBuilder` (port of `mapChapters`, increment index only when added),
  `util::{substring_after, substring_after_last, substring_before, non_empty}`,
  `url_encoded`, `web().post_payload(url, "a=b", None)`, `Error::parse(msg, url)`,
  `self.base.source_content_rating()` for `isNsfwSource`.
- Function-overriding subclasses: a `pub const HAND_PACK: &str` TOML in the module with a
  variant key (see `foolslide::DetailsStyle`), not a separate parser.
- Offline tests in the module: list, details with chapters (order, numbers, dates), pages,
  and `validate_pack`/`load_pack` of `HAND_PACK`.

## 3. Wire it up

- `engines/mod.rs`: `pub mod <engine>;`
- `crates/kt2toml/src/main.rs`: an `EngineSpec` (dir, base class, Kotlin prop -> TOML key,
  `Kind`), the match arm, the error message and the `--engine` doc comment.
- Generate the pack (never hand-edit):
  `cargo run -q -p rustatsu-kt2toml -- --parsers ../kotatsu-parsers --engine <engine> --exclude-domains crates/parsers/sources/excluded-domains.txt`
- `registry.rs`: `const <ENGINE>_PACK = include_str!(..)` and a `load_pack::<Engine>` block
  (plus the hand pack).

## 4. Verify (one cargo command at a time)

```sh
cargo fmt --all && cargo test -q -p rustatsu-parsers && cargo clippy -q --workspace --all-targets -- -D warnings
cargo build -q -p rustatsu-cli
./target/debug/rustatsu check-reading --timeout 45 <file-with-source-names>
MSYS_NO_PATHCONV=1 oracle/compare.sh list|details|pages <SOURCE> [url]
```
- If upstream fails on a site the same way, it is not a porting bug.
- New sources that fail live checks go into `crates/parsers/sources/disabled-sources.txt`
  with a reason (`NAME  # reason`); `registry` test checks every name exists.

## 5. Record

- ROADMAP.md Phase 2 progress note; AGENTS.md section 5 source counts (keep it short).
- `obsidian/Rustatsu Progress.md` log line and `obsidian/Sources.md` engine row.
