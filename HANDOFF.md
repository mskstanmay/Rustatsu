# Handoff, 2026-12-26 (night)

Read `AGENTS.md` first (owner's rules, environment, layout). This file holds only what is still open.
**This repository is public.** Keep secrets, user names, email addresses and home folder paths out of it.

## What the owner asked for, in this order

1. **Add more sources.** Done for today: 223 work, 172 did this morning. About 15 sites are left to look at (below).
2. **Make the app more user friendly.** Done on 2026-12-26; what changed is in ROADMAP "Ease of use".
3. **Make it work on Linux and macOS.** The code is written (ROADMAP "Linux and macOS"), but **nothing has run there yet**.
   **This is next**, see below.
4. **Then a phone version.** Not started. Before any phone code: ask about design, and ask before installing anything
   (NDK, Rust Android targets and tauri-cli are missing).

How they want commits: straight on `main`, no branches, short readable messages, only when they ask. Pushing needs its own yes.

## Current state

- **New today:** 13 sources from forks, and parsers for ComicK, MangaBall (29 languages), MangaKatana, MangaK, Comizy,
  ToonTop, Asura, Atsumaru, NyxScans and SanaScans. All were read live from the list to the pages; details in ROADMAP Phase 2.
- **Checks:** 279 Rust tests, 25 UI tests and clippy pass on Windows. The 347 sample cases and the smoke test passed before the updater was
  added; the owner does not want smoke tests run on this computer.
- **Windows:** the owner tried the app by hand on 2026-12-26 and says it works. That was before the animations (ROADMAP "Movement").
- **Exe for the owner:** `target/Rustatsu-preview-2.exe` (debug build with all new sources, uses the normal library).
  `target/Rustatsu-preview.exe` is the older one without them.
- **Git:** the work on ease of use, the animations, Linux and macOS and the project page is pushed.
- **GitHub check at `0e943f1`** (run 51975252041): Windows, `ui` and `kotlin` pass, **Linux fails** (not looked at yet). macOS and the run
  "Packages" (51975303535) were not finished. The owner paused Linux and macOS.
- **Project page:** https://mskstanmay.github.io/Rustatsu/ (`docs/`, see AGENTS.md section 5). When the number of sources changes, or an installer, MangaDex, Linux/macOS or real accounts
  work, update the status lists in `docs/index.html`. The browser tab shows the app's orange "R" icon, which does not
  match the design; a new icon was suggested, not decided.

## Next: Linux and macOS

This computer has neither, so only GitHub can try it:

1. Look at the job `check` on Linux and macOS: clippy first, then the step "use the app". Its screenshots are attached to the run.
2. Start the workflow "Packages" by hand and see whether the packages build and start.
3. If all of it passes, update the status list in `docs/index.html` ("Linux and macOS", "An installer") and the same sentence in `README.md`.

What these runs cannot show: notifications, file pickers, a real browser check, and how it feels with a real screen and mouse.
Someone with a Mac and a Linux PC has to try those.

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

## Releases

- **0.1.0 is published** (tag `v0.1.0`): one unsigned `Rustatsu.exe` for Windows, built on the owner's computer with
  `cargo build --release -p rustatsu-app`. It was replaced once on 2026-12-26: the first file, `Rustatsu-0.1.0-windows-x64.exe`, could not
  update itself. Release builds open no console window; debug builds do.
- **The app updates itself** from these releases (`update.rs`, ROADMAP "Updates"), so every release reaches all users.
- **Not signed, on purpose.** The owner wants nothing that costs money and decided against SignPath. The website, the README and the
  release notes explain the warning of Windows.
- Next release: raise the version in `Cargo.toml` (only there), build from a pushed commit, start the exe once, then
  `gh release create v<version>`. The file **must** be called `Rustatsu.exe` and the tag must be the version, or nobody gets the update.
  Put its SHA-256 in the notes.
- Not tried on a second PC or on Windows 10.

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
3. **Real accounts** for trackers, sync, Discord and MangaLib. So far tested with stand-in servers only.
4. **Click one Windows notification** and see whether it opens the right page. Also use the file and folder
   pickers once (Downloads, Settings > Files and backup), and a proxy if you have one.
5. **MangaDex:** may the app identify itself as "Rustatsu" there, to test whether it is then allowed in?
   Nothing has been tried or changed. 41 titles of the library come from MangaDex.

6. **Personal details in the public repository:** `reports/desktop-final.stdout.log` shows the Windows user name, the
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
