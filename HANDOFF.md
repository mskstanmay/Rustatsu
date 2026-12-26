# Handoff, 2026-12-26 (evening)

Read `AGENTS.md` first (owner's rules, environment, layout). This file holds only what is still open.
Where it differs from `AGENTS.md` sections 5 and 7 ("porting more sources gains almost nothing", Android on
hold), this file is newer.

## What the owner asked for, in this order

1. **Add more sources** "by scouring the internet", with https://everythingmoe.com/ as one of the places to look.
2. **Make the app more user friendly.**
3. **Then a phone version.** Before any phone code: ask about design, and ask before installing anything (NDK,
   Rust Android targets and tauri-cli are missing).

The owner wants the result as an exe to try. They then stopped the session to continue in a new chat.

## Current state

- The 182 test entries are gone. The 13 sources that work are in `sources/updates/{madara,mangareader}.toml` and were
  read live again on 2026-12-26: 185 enabled sources. All checks pass (251 Rust tests, 16 UI tests, 347 sample cases).
- **No new parser file exists.** ComicK and MangaBall were written twice, but neither attempt was saved, compiled or
  tested. The last drafts are in the transcript, as `Write` calls for `comick.rs` and `mangaball.rs` near the end:
  `C:\Users\mskst\.claude\projects\t--Git-Repos-Rustatsu\4330a87f-dcd0-4c16-a297-acf949e59cdf.jsonl`
- **Good exe for the owner:** `target/Rustatsu-preview.exe` (built 17:52, before the source changes; started and
  searched successfully). It uses the normal library. `target/debug/rustatsu-app.exe` is the same build.
- Done today and in that exe: the ten design audit findings (ROADMAP "Design audit") and adding categories in the
  Categories dialog. Last full check, before the category and source changes: 250 Rust tests, clippy and 347 sample cases
  clean. The 16 UI tests passed after the category change.
- CI, first run after the push (commit `77bfcf3`): `ui` and `kotlin` pass. **`check` fails on Linux and macOS** in clippy:
  `open_route` (`crates/app/src/notify.rs:109`) is only used on Windows, so it counts as dead code there. Not fixed yet.
- Everything up to `77bfcf3` is pushed.
- **Project page:** https://mskstanmay.github.io/Rustatsu/ (`docs/`, see AGENTS.md section 5). When the number of sources
  changes, or an installer, MangaDex, Linux/macOS or real accounts work, update the status lists in `docs/index.html`.
  The browser tab shows the app's orange "R" icon, which does not match the design; a new icon was suggested, not decided.

## Sources at a glance

The preview exe has 172 enabled sources (169 worked when all were read live on 2026-12-26) and 127 under "Ask for a
browser check". None of the new ones are in it.

| Group | Status | Adds |
|---|---|---|
| The 13 listed in step 1 | Done; not yet in the preview exe | 13 (total 185) |
| ComicK | Site reachable again; parser drafted, not saved or tested | 1 |
| MangaBall, 42 languages | Site answers; parser drafted, not saved or tested | 42 |
| MangaKatana, Atsumaru, MangaK (3 sites), Asura, NyxScans, SanaScans | Sites answer; parsers not written | 8 (total about 236) |
| About 15 more (step 4) | Sites are up; not examined | unknown |
| Mangakakalot, Manganato, Mangadot, Toonkotsu, OniSaga, LikeManga | Browser check; left out for now | 0 |

For English readers the gain is about 15 sources, because MangaBall counts once per language. MangaDex (41 of the
owner's titles) is still blocked by its anti-bot check.

## Next steps for the sources

1. **Clean up the test entries.** Done. Of the 182, 144 failed to connect; their 140 addresses have no DNS record
   (public DNS agrees), so they need no retry.
2. **Write the parsers** (Kotlin in the Kotatsu-Redo fork under `site/`; each needs offline tests and a live check):
   - ComicK (`COMICK_FUN`, `all/ComickFunParser.kt`), first because 152 of the owner's titles come from it. Put
     `comick.art` before `comick.live`: the search of the latter asks for a browser check. Title ids (slug) equal
     Kotatsu's, chapter ids do not, so the place inside a title may be lost; not tested. The site changed since the
     fork: the cursor is `next_cursor`, genres are `md_comic_md_genres[].md_genres`, other titles `md_titles`. The
     chapter list has 60 uploads per page and many pages (28 for one title).
   - MangaBall (`all/MangaBall.kt`): one parser, 42 languages. Its POST needs a bare `application/json`.
   - MangaKatana, Atsumaru (`en/AtsuMoe.kt`), MangaK (`mangak/`: MANGAKIO, COMIZYIO, TOONTOPIO), Asura
     (`en/AsuraScansParser.kt`; skips paid chapters, puts shuffled tiles back).
   - NYXSCANS and SANASCANS: their API answers like the existing `en/iken.rs`; try adding them there.
   - All of these answered a normal request today.
3. **Left out because of rule 3:** the fork's Atsumaru code resets the site's reading limit through a download
   link and reorders shuffled pages; show a "limit reached" error instead. Mangakakalot and Manganato lists, Mangadot,
   Toonkotsu, OniSaga and LikeManga ask for a browser check.
4. **More candidates**, up but not examined: XComic (28 languages), QToon, MangaHere, Webnex, MangaTaro, MangaHub,
   MangaCloud, Mangago, AllManga (mkissa.to), KappaBeast, MistScans, Elftoon, RinkoComics, QiScans, Azora, and moved
   sites (Rawkuma, Kiryuu, MangaWorld, WestManga and others). Not in any fork: yaoi.me, swarm.ws, baetoon.com,
   toon18x.com, kuramanga.com. The Mihon source list was downloaded but not used.
5. Run everything in AGENTS.md section 6, update counts and docs, build, and give the owner a new preview exe.

Evidence and scripts: `reports/new-sources-2026-12-26/` (`probe.json` which sites answered, `res-*.json` the live test).
The scripts expect the layout of the scratch folder, which a reboot may clear:
`C:\Users\mskst\AppData\Local\Temp\claude\s\267026839716\scratchpad\sources`. The forks can be cloned again (read them as
text, do not run them):

| Folder | Repository | Commit |
|---|---|---|
| `redo` (best) | Kotatsu-Redo/kotatsu-parsers-redo | `e3c7c00` |
| `wakeup` | perfectusmim1/kotatsu-parsers-wakeup | `8f5edfd` |
| `shiro` | ShiroKazane/kotatsu-parsers | `e059f92` |
| `hanten` | DezFix/hanten-parsers | `de87986` |
| `keiyoushi` (Mihon) | keiyoushi/extensions-source | `1284757b` |

## Ease of use

Not started. One idea was offered and not answered: when a search finds nothing, suggest the likely title (the
owner typed "omniscent reader's" and thought the app was broken).

## Sharing the exe with others

The owner asked whether they can give the exe to other people. Answer: fine for one or two friends as a test, better as a
release build for anyone else. Nothing was built or published for this.

- Checked in `target/Rustatsu-preview.exe`: 64-bit, single file, no Visual C++ runtime needed, no user name, email or
  user folder inside (one `T:\Git Repos` path is). The library is stored separately. Not tried on a second PC.
- It is a debug build: a console window opens next to the app, and closing it closes the app. Check that a release
  build has none.
- Not signed, so SmartScreen warns. Needs WebView2 (part of Windows 11, on most Windows 10 PCs). No automatic updates.
- GPL-3.0: whoever gets the app must be able to get the matching source code; push the commit an exe was
  built from. Many sources are unofficial sites, so sharing in public carries more legal risk.
- Suggested order: finish the sources, release build, push (only when the owner asks), then share both.
- Offered and not answered: a release build of the current version.

## Waiting for the owner

1. **Library.** The app runs with an empty library. The real one (396 titles, 394 history entries,
   7 bookmarks) is `Desktop\library.db`. To move it back:
   1. Close Rustatsu.
   2. Move `library.db`, `library.db-wal` and `library.db-shm` out of `%APPDATA%\org.rustatsu.app`.
   3. **Copy** the Desktop file into that folder, so the original stays as a backup.
   Agents: leave both alone; the owner wants to do this later.
2. **One protected site that shows titles.** Sources, "Ask for a browser check", MangaMana or KomikZoid,
   "Open website", pass the check, then see whether titles appear. If they do, compare the ports marked
   "not yet read live" in `disabled-sources.txt` with the real pages. If the site still refuses, record
   it as blocked. BATCAVE is blocked in a normal browser too. READCOMICSONLINE was let through but shows
   no titles; the owner said to leave it.
3. **Push.** Done on 2026-12-26 up to the project page. Later work still needs the owner's word.
4. **Real accounts** for trackers, sync, Discord and MangaLib. So far tested with stand-in servers only.
5. **Click one Windows notification** and see whether it opens the right page. Also use the file and folder
   pickers once (Downloads, Settings > Files and backup), and a proxy if you have one.
6. **MangaDex:** may the app identify itself as "Rustatsu" there, to test whether it is then allowed in?
   Nothing has been tried or changed. 41 titles of the library come from MangaDex.

## Good to know

- Titles from VORTEXSCANS and HIVECOMIC have other ids than in Kotatsu (reason in `en/iken.rs`). Imported
  ones keep working, but show up as not in the library when found again by browsing. The owner's library
  has none.
- MAGUSMANGA: its titles also have other ids than in Kotatsu (the website was rebuilt).
- HIVECOMIC limits how fast its pages may be read (HTTP 429). Wait two minutes, do not retry in a loop.
