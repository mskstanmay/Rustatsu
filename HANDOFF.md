# Handoff, 2026-12-26 (night)

Read `AGENTS.md` first (owner's rules, environment, layout). This file holds only what is still open.
**This repository is public.** Keep secrets, user names, email addresses and home folder paths out of it.

## What the owner asked for, in this order

1. **Add more sources.** Done for today: 223 work, 172 did this morning. About 15 sites are left to look at (below).
2. **Make the app more user friendly.** Not started. **This is next.**
3. **Then a phone version.** Not started. Before any phone code: ask about design, and ask before installing anything
   (NDK, Rust Android targets and tauri-cli are missing).

How they want commits: straight on `main`, no branches, short readable messages, only when they ask. Pushing needs its own yes.

## Current state

- **New today:** 13 sources from forks, and parsers for ComicK, MangaBall (29 languages), MangaKatana, MangaK, Comizy,
  ToonTop, Asura, Atsumaru, NyxScans and SanaScans. All were read live from the list to the pages; details in ROADMAP Phase 2.
- **Checks:** 274 Rust tests, 16 UI tests, 347 sample cases and clippy pass on Windows.
- **Exe for the owner:** `target/Rustatsu-preview-2.exe` (debug build with all new sources, uses the normal library).
  `target/Rustatsu-preview.exe` is the older one without them.
- **Git:** pushed up to `c7df665`. The commits after it (new sources, check fix, docs) are only on this computer.
- **GitHub check:** `check` fails on Linux and macOS up to `c7df665`, because `open_route` in `crates/app/src/notify.rs` is
  only used on Windows. The fix is committed but could not be tried on those systems: look at the first run after the
  push. Clippy stops at the first problem, so another one may show up behind it. `ui` and `kotlin` pass.
- **Project page:** https://mskstanmay.github.io/Rustatsu/ (`docs/`, see AGENTS.md section 5). The count of 223 sources goes
  online with the next push. When the number of sources changes, or an installer, MangaDex, Linux/macOS or real accounts
  work, update the status lists in `docs/index.html`. The browser tab shows the app's orange "R" icon, which does not
  match the design; a new icon was suggested, not decided.

## Next: ease of use

One idea was offered and not answered: when a search finds nothing, suggest the likely title (the owner typed
"omniscent reader's" and thought the app was broken). Seen today: some ComicK descriptions show raw Markdown
(`**bold**`, `[text](address)`).

## Sources still open

- **ComicK with the owner's real library** is not tried. The title ids match, the chapter ids do not, so the place inside
  a title may be lost.
- **Up, but not examined:** XComic (28 languages), QToon, MangaHere, Webnex, MangaTaro, MangaHub, MangaCloud, Mangago,
  AllManga (mkissa.to), KappaBeast, MistScans, Elftoon, RinkoComics, QiScans, Azora, and moved sites (Rawkuma, Kiryuu,
  MangaWorld, WestManga and others). Not in any fork: yaoi.me, swarm.ws, baetoon.com, toon18x.com, kuramanga.com. The
  Mihon source list was downloaded but not used. https://everythingmoe.com/ was the owner's suggestion for finding more.
- **Left out because of rule 3** (browser check): Mangakakalot, Manganato, Mangadot, Toonkotsu, OniSaga, LikeManga.
  MangaDex is blocked by its own check.
- After adding any: AGENTS.md section 6, then counts (AGENTS.md, `obsidian/`, `docs/index.html`) and a new preview exe.

Evidence and scripts of the first search: `reports/new-sources-2026-12-26/`. The scripts expect a scratch folder that may be
gone. The forks can be cloned again (read them as text, do not run them):

| Folder | Repository | Commit |
|---|---|---|
| `redo` (best) | Kotatsu-Redo/kotatsu-parsers-redo | `e3c7c00` |
| `wakeup` | perfectusmim1/kotatsu-parsers-wakeup | `8f5edfd` |
| `shiro` | ShiroKazane/kotatsu-parsers | `e059f92` |
| `hanten` | DezFix/hanten-parsers | `de87986` |
| `keiyoushi` (Mihon) | keiyoushi/extensions-source | `1284757b` |

## Sharing the exe with others

The owner asked whether they can give the exe to other people. Answer: fine for one or two friends as a test, better as a
release build for anyone else. Nothing was built or published for this.

- Checked in the first preview exe: 64-bit, single file, no Visual C++ runtime needed, no user name, email or user folder
  inside (one `T:\Git Repos` path is). The library is stored separately. Not tried on a second PC.
- It is a debug build: a console window opens next to the app, and closing it closes the app. Check that a release
  build has none.
- Not signed, so SmartScreen warns. Needs WebView2 (part of Windows 11, on most Windows 10 PCs). No automatic updates.
- GPL-3.0: whoever gets the app must be able to get the matching source code; push the commit an exe was
  built from. Many sources are unofficial sites, so sharing in public carries more legal risk.
- Suggested order: push, release build, then share both. A release build was offered and not answered.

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
3. **Push** the commits after `c7df665`.
4. **Real accounts** for trackers, sync, Discord and MangaLib. So far tested with stand-in servers only.
5. **Click one Windows notification** and see whether it opens the right page. Also use the file and folder
   pickers once (Downloads, Settings > Files and backup), and a proxy if you have one.
6. **MangaDex:** may the app identify itself as "Rustatsu" there, to test whether it is then allowed in?
   Nothing has been tried or changed. 41 titles of the library come from MangaDex.

7. **Personal details in the public repository:** `reports/desktop-final.stdout.log` shows the Windows user name, the
   docs describe the library, and commits carry the owner's email address. The owner was told and has not decided. Older
   commits keep them even if the files are cleaned.

## Good to know

- Titles from VORTEXSCANS and HIVECOMIC have other ids than in Kotatsu (reason in `en/iken.rs`). Imported
  ones keep working, but show up as not in the library when found again by browsing. The owner's library
  has none.
- MAGUSMANGA: its titles also have other ids than in Kotatsu (the website was rebuilt).
- HIVECOMIC limits how fast its pages may be read (HTTP 429). Wait two minutes, do not retry in a loop.
- MangaBall answers HTTP 429 after about 60 quick requests. Check its languages slowly, one at a time.
- Asura's repair of shuffled pages is tested offline only: none of 28 live chapters was shuffled.
