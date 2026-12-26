# Handoff, 2026-12-27

Read `AGENTS.md` first (owner's rules, environment, layout). This file holds only what is still open.
**This repository is public.** Keep secrets, user names, email addresses and home folder paths out of it.

## What the owner asked for, in this order

1. **Add more sources.** Done for today: 223 work, 172 did this morning. About 15 sites are left to look at (below).
2. **Make the app more user friendly.** Done on 2026-12-26; what changed is in ROADMAP "Ease of use".
3. **Make it work on Linux and macOS.** Parked by the owner on 2026-12-26 ("let it be there"). See "Parked" below.
4. **Then an Android version. This is the current work**, see below. Ask before installing anything beyond the approved list.

How they want commits: straight on `main`, no branches, short readable messages, only when they ask. Pushing needs its own yes.

## Current state

- **New today:** 13 sources from forks, and parsers for ComicK, MangaBall (29 languages), MangaKatana, MangaK, Comizy,
  ToonTop, Asura, Atsumaru, NyxScans and SanaScans. All were read live from the list to the pages; details in ROADMAP Phase 2.
- **Checks:** 279 Rust tests, 25 UI tests and clippy pass on Windows. The 347 sample cases and the smoke test passed before the updater was
  added; the owner does not want smoke tests run on this computer.
- **Windows:** the owner tried the app by hand on 2026-12-26 and says it works. That was before the animations (ROADMAP "Movement").
- **Exe for the owner:** the published `Rustatsu.exe`, in the Downloads folder. The preview builds are deleted. `target/debug` was cleared on
  2026-12-27, so the next debug build or test run compiles everything again.
- **Library:** `%APPDATA%\org.rustatsu.app` and `%LOCALAPPDATA%\org.rustatsu.app` are links to `T:\Software\RustatsuData` since 2026-12-27.
  The owner has used the app with a library there since then.
- **Git:** the work on ease of use, the animations, Linux and macOS and the project page is pushed.
- **GitHub check at `4210264`:** Windows, `ui` and `kotlin` pass, Linux fails in the smoke test (see "Parked").
- **Project page:** https://mskstanmay.github.io/Rustatsu/ (`docs/`, see AGENTS.md section 5). When the number of sources changes, or an installer, MangaDex, Linux/macOS or real accounts
  work, update the status lists in `docs/index.html`. The browser tab shows the app's orange "R" icon, which does not
  match the design; a new icon was suggested, not decided.

## Next: the Android version (Phase 8)

Status: **started on 2026-12-27.** Facts below were read that day from the sources of the versions in `Cargo.lock` (tauri 2.12.7,
wry 0.57.4, tao 0.37.3, tauri-plugin-dialog 2.8.4) and from this computer.

### What the owner decided (2026-12-27)

1. **Build here.** Approved installs, and only these: NDK on `T:`, Rust target `aarch64-linux-android`, SDK platform 36.
   tauri-cli runs through `npx --yes @tauri-apps/cli@2`, without an install.
2. **Test on the owner's phone over USB** (Android 17, 64-bit ARM). The emulator was not chosen: do not start it.
3. **Rustatsu's look**, arranged for fingers. Bar at the bottom with five tabs: **History, Favourites, Explore, Feed, Downloads**.
   Search and settings are reached from the top.
4. **Reader:** 3x3 tap zones, swipe, pinch and double-tap zoom, volume keys (a setting, off at first).
5. **First version:** browse, details, reader, library, backup import **and updating itself**. Later: checks and logins, downloads
   in the background, notices about new chapters.
6. **No Discord on Android**; the setting is hidden there.
7. **Oldest Android: 7 (API 24).**

### What is there (2026-12-27; first run on the owner's phone the same day)

- **Tools:** NDK r28c in `T:\Software\AndroidNdk`, Rust target `aarch64-linux-android`, SDK platform 36 (37.0 was there; the project
  compiles against 37). `crates/app/android.sh` sets everything up and builds; it is the only command needed.
- **Program:** `src/lib.rs` is the app, `src/main.rs` only runs it. `src/platform.rs` has what differs between computers and Android and
  calls the app's Kotlin code, `gen/android/app/src/main/java/org/rustatsu/app/DevicePlugin.kt` (full screen, system bars, volume keys,
  screen on, back button, names of picked files, installing an update).
- **HTTPS:** Android uses Mozilla's certificates from `webpki-root-certs` (`base_client_builder` in `crates/net`), not
  `rustls-platform-verifier`. No Kotlin part, no unsafe code, and Android 7.0 knows the newer authorities. Every client must
  start from `base_client_builder`, a plain `reqwest::Client` does not work there.
- **Interface:** `isAndroid` in `core.js`, the class `touch` in `style.css`, `reader/fingers.js` for gestures (decisions in `reader/logic.js`, tested).
  `window.rustatsuBack` in `app.js` answers the back button.
- **Files:** picked files are copied to the cache under their names, because Android only gives `content://` addresses.
- **Updates:** `update.rs` takes `Rustatsu.apk` from the release. Test builds never update themselves.
- **Test build:** installs as "Rustatsu test" (`org.rustatsu.app.test`), next to the real app and with a library of its own.
  The id suffix is set in `tauri.conf.json` (the tauri command removes it from the Gradle file otherwise); the version comes from the workspace `Cargo.toml`.
- Hidden on Android so far: website checks and logins, notifications, folder settings, Discord, keys.

### To check on the phone

Seen working on 2026-12-27: start (0.6 s), welcome page, MangaPill title page with cover, chapter pages in the reader. The published build also read a ComicK chapter. The owner says the app
works; the points below were not checked one by one.

1. Starts, MangaPill shows covers, a chapter opens. Log: `adb logcat -s RustStdoutStderr` (tao sends it there).
2. System bars, camera cutout, keyboard, turning the phone, back button in reader, panels, dialogs and tabs.
3. Tap zones, swipe, pinch, double tap, volume keys, long strips (memory).
4. Import of a Kotatsu backup, adding `.cbz` files, export of a backup.

### What works on Android as it is (by the sources)

- `rimg://` images: custom protocols are answered at `http://rimg.localhost`, as on Windows, so the CSP and `convertFileSrc` fit. A request
  times out after 30 s and answers are never cached by the webview (`no-store`).
- Picking and saving single files. **They come back as `content://` addresses, not paths**; `backups.rs`, `commands.rs` and `local.rs` expect paths.
- `eval_with_callback`, `on_navigation`, `on_page_load`, `cookies_for_url`.
- The core crates have no window code. `rusqlite` compiles C, so it needs the NDK.

### What still needs an Android version

| Part | Why | Kotatsu's counterpart |
|---|---|---|
| `browser.rs` | Biggest piece, see below | `CloudFlareActivity.kt`, `BrowserActivity.kt`, `AndroidCookieJar.kt` |
| Folder picker (`local.rs`) | `blocking_pick_folder` does not exist there | "On device" screens |
| `notify.rs` | `notify-rust` is for desktops. Needs a channel and the permission question of Android 13 | `TrackWorker.kt` |
| New chapters, downloads | Run only while the app is open; Android stops apps in the background. Needs WorkManager or a foreground service | `TrackWorker.kt`, `DownloadWorker.kt` |
| `presence.rs`/`discord.rs` | Talks to the Discord program on the same computer | — |
| `oauth.rs` | Listens on 127.0.0.1 while the system browser is in front. May work, may be stopped in the background: try it | — |
| Proxy for websites | wry cannot set a proxy on Android | — |

`browser.rs` in detail:

- A second window is a second Android activity: it needs its own class in the manifest and
  `WebviewWindowBuilder::activity_name("...")`. Without a name tao looks for a free activity and finds none.
- `cookies()` always returns an empty list, and `cookies_for_url` returns only `name=value`: no domain, path or expiry. So
  `with_check_cookies` finds nothing and `import` stores every cookie for one host only. Check on a real phone whether `cf_clearance` (a
  partitioned cookie) is among them.
- `set_cookie`/`delete_cookie` do nothing, windows cannot be invisible, `on_new_window` is not called. Logging out needs another way
  than `forget_stored_login`.
- If this gets awkward, a small Kotlin activity like Kotatsu's may be simpler than Tauri's second window.
- Rule 3 stays: the user passes the check, the app only takes over the session.

### Order of work

1. ~~Library, entry point, HTTPS, touch interface, files~~ (written, see above).
2. Run it on the owner's phone and fix what turns up.
3. Check the Windows app again (fmt, clippy, all tests).
4. Import the owner's Kotatsu backup on the phone.
5. ~~Signing key~~ (made, see below). Updating itself can only be tried with the next release.
6. Later: checks and logins, then background work and notifications.

Pitfalls to expect:

- **Signing key:** `T:\Software\RustatsuSigning` (key and password file). `android.sh release` uses it. Updates only install when signed with the
  **same** key, so the owner has to keep a copy. It must never get into this public repository, and its password into no log.
- The Windows app reads the **latest** GitHub release and needs `Rustatsu.exe` in it. A release with only an APK would break its updates.
- An Android `target` folder comes on top of the Windows one, and the owner already found that too big (about 18 GB). Offered, not answered: less debug
  information in the build settings.
- Do not run Gradle or `tauri android` next to another cargo command (AGENTS.md section 3).
- Heavy builds slow the owner's computer; they have asked twice to pause for that.

## Parked: Linux and macOS

Do not work on this unless the owner asks.

- **Packages work:** the run "Packages" (51975303535) built the `.deb`, `.AppImage` and `.dmg` and started them.
- **The CI job `check` fails on Linux** (seen on macOS too), in the smoke test only, when it opens the reader: `Module name, '/js/core.js'
  does not resolve to a valid URL`. That is a mistake in `ui-tests/smoke/page.js`, not in the app; `new URL('/js/core.js', location.href)` is the likely
  fix. So a red CI on `main` is expected until then; Windows, `ui` and `kotlin` pass.
- Nobody has tried notifications, file pickers or a browser check on a real Mac or Linux PC.

## Sources still open

- **ComicK with the owner's real library** is not tried. The title ids match, the chapter ids do not, so the place inside
  a title may be lost.
- **Up, but not examined:** XComic (28 languages), QToon, MangaHere, Webnex, MangaTaro, MangaHub, MangaCloud, Mangago,
  AllManga (mkissa.to), KappaBeast, MistScans, Elftoon, RinkoComics, QiScans, Azora, and moved sites (Rawkuma, Kiryuu,
  MangaWorld, WestManga and others). Not in any fork: yaoi.me, swarm.ws, baetoon.com, toon18x.com, kuramanga.com. The
  Mihon source list was downloaded but not used. https://everythingmoe.com/ was the owner's suggestion for finding more.
- **Left out because of rule 3** (browser check): Mangakakalot, Manganato, Mangadot, Toonkotsu, OniSaga, LikeManga.
  MangaDex is blocked by its own check.
- After adding any: AGENTS.md section 6, then counts (AGENTS.md, `docs/index.html`).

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
- **`Rustatsu.apk` was added to 0.1.0 on 2026-12-27**, signed with the owner's key and started on the phone before. It is built from a newer commit than the
  tag; the release notes name it.
- **The app updates itself** from these releases (`update.rs`, ROADMAP "Updates"), so every release reaches all users.
- **Not signed, on purpose.** The owner wants nothing that costs money and decided against SignPath. The website, the README and the
  release notes explain the warning of Windows.
- Next release: raise the version in `Cargo.toml` (only there), build from a pushed commit, start the exe once, then
  `gh release create v<version>`. The file **must** be called `Rustatsu.exe` and the tag must be the version, or nobody gets the update.
  Put its SHA-256 in the notes. Every release also needs `Rustatsu.apk` from `crates/app/android.sh release`, tried on the phone first.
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
