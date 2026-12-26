// The reader. Two layouts share one position (chapter, page, place inside the page):
// "webtoon" (reader/strip.js) and "ltr" / "rtl" (reader/paged.js).
//
// `r` is the open reader. Its parts in reader/ get it as an argument: they read the position
// from it and call its functions, and never each other's, except for turning pages.

import {
  action, browserButton, button, chapterName, colourBars, dialog, errorBox, h, iconButton, invoke, isAdultTitle, isAndroid, isOn, log, pauseImages, prefs,
  resumeImages, saveSetting, shown, state, toast,
} from './core.js';
import { createAutoScroll } from './reader/autoscroll.js';
import { READER_KEYS, keyList } from './help.js';
import { paint } from './reader/colours.js';
import { keyHandler } from './reader/keys.js';
import { hasStripTag, isLong, modeId, modeOf, readPart } from './reader/logic.js';
import { pageUrl } from './reader/page.js';
import { showPaged, spreadNow } from './reader/paged.js';
import { createPanels } from './reader/panels.js';
import { STRIP_MAX, STRIP_MIN, showStrip } from './reader/strip.js';

const el = document.getElementById('reader');
let active = null;

export function closeReader() {
  active?.close();
}

/** Android's back button: closes a panel, then the reader. */
export function readerBack() {
  if (active && !active.panels.close()) active.close();
}

// ---------- opening ----------

/** 18+ titles the user has already answered about since the app started. */
const answered = new Map();

/** Whether to keep this reading out of the history. Port of `ReaderViewModel.isIncognitoMode`. */
async function readsPrivately(manga) {
  if (isOn('incognito')) return true;
  if (!isAdultTitle(manga)) return false;
  const setting = state.settings.incognito_nsfw || 'ASK';
  if (setting !== 'ASK') return setting === 'ENABLED';
  if (!answered.has(manga.id)) {
    const answer = await dialog('Read this 18+ title without history?', (close) => {
      const always = h('input', { type: 'checkbox' });
      const say = (value) => close({ value, always: always.checked });
      return [
        h('p', { text: 'Without history, Rustatsu does not remember that you read it or where you stopped.' }),
        h('label', { class: 'check' }, always, h('span', { text: 'Do the same for every 18+ title' })),
        h('div', { class: 'actions end' }, button('Keep history', () => say(false)), button('Without history', () => say(true), { kind: 'primary' }))];
    });
    if (!answer) return null;
    if (answer.always) await saveSetting('incognito_nsfw', answer.value ? 'ENABLED' : 'DISABLED');
    answered.set(manga.id, answer.value);
  }
  return answered.get(manga.id);
}

/** `chapters` is one translation in reading order; downloaded ones have source LOCAL. */
export async function openReader(manga, chapters, index, { page = 0, scroll = 0, partial = false, incognito = false } = {}) {
  closeReader();
  if (!chapters[index]) return;
  // Null: the user closed the question, so they do not want to read now.
  const silent = incognito || await readsPrivately(manga);
  if (silent == null) return;
  const r = {
    el, manga, chapters, silent, partial, index, page, pages: [],
    // Kotatsu stores pixels in `scroll`; only a fraction makes sense here.
    scroll: scroll >= 0 && scroll < 1 ? scroll : 0,
    /** Settings of this title, see `MangaPrefs` in Rust. */
    own: { ...await invoke('manga_prefs', { mangaId: manga.id }).catch(() => ({})) },
    slim: { ...manga, chapters: null },
    mode: null, zoom: 1, wide: new Set(), auto: false, fullscreen: false, closed: false,
    /** The layout on screen; `strip` is set while it is a column. */
    layout: null, strip: null,
  };
  r.saveOwn = () => invoke('set_manga_prefs', { manga: r.slim, prefs: r.own }).catch((e) => log('warn', `title settings: ${e}`));
  const opener = document.activeElement;
  addProgress(r);
  addBookmarks(r);
  addPages(r);
  addLayouts(r);
  addMoves(r);
  addBars(r);

  const onKey = keyHandler(r);
  // Sent by `MainActivity` while `set_reading` says so.
  const onVolume = (e) => { if (!document.querySelector('dialog[open]')) r.layout?.step(e.detail); };
  let awake = null;
  r.close = async () => {
    if (r.closed) return;
    r.closed = true;
    active = null;
    document.removeEventListener('keydown', onKey);
    window.removeEventListener('volume', onVolume);
    r.stopIdle();
    r.setAuto(false);
    awake?.release().catch(() => {});
    if (r.fullscreen) r.toggleFullscreen(false);
    r.clearLayout();
    el.hidden = true;
    el.replaceChildren();
    if (isAndroid) {
      invoke('set_reading', { volumeKeys: false, keepAwake: false }).catch(() => {});
      colourBars();
    }
    resumeImages(document.getElementById('main'));
    opener?.focus?.();
    await r.save();
    invoke('reader_closed').catch(() => {});
    // Lets the page underneath show the new reading position.
    document.querySelector('#main > .view')?.dispatchEvent(new Event('refresh'));
    window.dispatchEvent(new Event('badge'));
  };
  active = r;

  el.hidden = false;
  pauseImages(document.getElementById('main'));
  r.body.focus();
  document.addEventListener('keydown', onKey);
  if (isAndroid) {
    window.addEventListener('volume', onVolume);
    invoke('set_reading', { volumeKeys: prefs.get('volumeKeys'), keepAwake: prefs.get('keepAwake') }).catch((e) => log('warn', `reading: ${e}`));
    colourBars();
  }
  // Keeps the screen on. The lock ends by itself while the window is hidden.
  if (prefs.get('keepAwake') && !isAndroid) {
    navigator.wakeLock?.request('screen').then((lock) => {
      if (r.closed) lock.release();
      else awake = lock;
    }).catch(() => {});
  }
  if (prefs.get('readerFullscreen')) r.toggleFullscreen(true);
  r.readBookmarks().catch(() => {});
  await r.open(index, page, r.scroll);
  if (!r.closed && r.pages.length && !prefs.get('readerKnown')) showHint(r);
  else r.hideSoon();
}

/** On the very first chapter: how to turn pages and where the controls are. */
function showHint(r) {
  const side = r.mode === 'rtl' ? 'left' : 'right';
  const ways = r.mode === 'webtoon'
    ? 'Scroll to read. The next chapter follows by itself.'
    : isAndroid ? `Swipe, or tap the ${side} side of the page for the next one.` : `Click the ${side} side of the page, turn the mouse wheel or press ${r.mode === 'rtl' ? '←' : '→'} for the next page.`;
  const hint = h('div', { class: 'reader-hint', role: 'dialog', 'aria-label': 'How to read' },
    h('h2', { text: 'How to read' }), h('p', { text: ways }),
    h('p', { text: isAndroid ? 'Tap the middle of the page to show the bars. Double tap or pinch to zoom.'
      : 'Click the middle of the page, or move to the top or bottom, to show the bars. The one at the top has the layout, chapters and bookmarks.' }),
    isAndroid ? null : h('details', {}, h('summary', { text: 'Keys' }), keyList(READER_KEYS)),
    h('div', { class: 'actions end' }, button('Got it', () => {
      prefs.set('readerKnown', true);
      hint.remove();
      r.body.focus();
      r.hideSoon();
    }, { kind: 'primary' })));
  r.showBars();
  el.append(hint);
  hint.querySelector('button').focus();
}

// ---------- bars ----------

/** The bars, the panels and the page area. */
function addBars(r) {
  const title = h('strong');
  const chapterLabel = h('button', { class: 'chapter-label', title: 'Chapters (C)', onclick: () => r.panels.toggle('chapters') });
  const markBtn = iconButton('bookmark', 'Bookmark this page (B)', () => r.toggleBookmark(), { 'aria-pressed': 'false' });
  const autoBtn = iconButton('play', 'Scroll by itself (A)', () => r.setAuto(!r.auto), { 'aria-pressed': 'false' });
  const tools = [
    markBtn,
    iconButton('save', 'Save this page (S)', (e) => r.savePage(e)),
    autoBtn,
    iconButton('grid', 'Pages (G)', () => r.panels.toggle('pages')),
    iconButton('list', 'Chapters (C)', () => r.panels.toggle('chapters')),
    iconButton('tune', 'Layout', () => r.panels.toggle('layout')),
    iconButton('fullscreen', 'Full screen (F)', () => r.toggleFullscreen())];
  const top = h('div', { class: 'rbar rbar-top' },
    iconButton('back', 'Close (Esc)', () => r.close()),
    h('div', { class: 'rtitle' }, title, chapterLabel, r.silent ? h('span', { class: 'silent', text: 'Not kept in history' }) : null),
    // A phone is too narrow for them; there they are at the bottom, near the thumb.
    isAndroid ? null : tools);
  const slider = h('input', { type: 'range', min: 1, max: 1, value: 1, 'aria-label': 'Page', oninput: () => r.goPage(Number(slider.value) - 1) });
  const counter = h('span', { class: 'counter' });
  const prevBtn = iconButton('back', 'Previous chapter (P)', () => r.goChapter(-1));
  const nextBtn = iconButton('forward', 'Next chapter (N)', () => r.goChapter(1));
  const bottom = h('div', { class: 'rbar rbar-bottom' }, prevBtn, slider, counter, nextBtn, isAndroid ? h('div', { class: 'rtools' }, tools) : null);
  const info = h('div', { class: 'rinfo', hidden: !prefs.get('readerInfo') });
  r.body = h('div', { class: 'rbody', tabindex: '-1' });
  r.panels = createPanels(r);
  r.setAuto = createAutoScroll(r, (on) => autoBtn.setAttribute('aria-pressed', String(on)));
  el.replaceChildren(r.body, info, top, bottom, ...r.panels.all);
  el.classList.remove('immersed');
  el.style.setProperty('--strip', `${prefs.get('stripWidth')}px`);
  paint(r);

  r.updateBars = () => {
    const count = r.pages.length;
    const chapter = chapterName(r.chapters[r.index]);
    title.textContent = shown(r.manga).title;
    info.hidden = !prefs.get('readerInfo');
    info.textContent = [chapter, count ? `${r.page + 1} / ${count}` : '',
      new Date().toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' })].filter(Boolean).join('   ');
    chapterLabel.textContent = chapter;
    counter.textContent = count ? `${r.page + 1} of ${count}` : '';
    slider.max = Math.max(count, 1);
    slider.value = r.page + 1;
    slider.disabled = count < 2;
    slider.dir = r.mode === 'rtl' ? 'rtl' : 'ltr';
    prevBtn.disabled = r.index <= 0;
    nextBtn.disabled = r.index >= r.chapters.length - 1;
    markBtn.setAttribute('aria-pressed', String(r.isMarked()));
  };

  // The bars hide while reading and return near the edges or on a click.
  let idle;
  r.stopIdle = () => clearTimeout(idle);
  r.showBars = () => { el.classList.remove('immersed'); r.stopIdle(); };
  r.hideBars = () => { if (!r.panels.isOpen() && !el.querySelector('.reader-hint') && !top.matches(':focus-within') && !bottom.matches(':focus-within')) el.classList.add('immersed'); };
  r.toggleBars = () => (el.classList.contains('immersed') ? r.showBars() : r.hideBars());
  r.hideSoon = () => { r.stopIdle(); if (!r.closed) idle = setTimeout(r.hideBars, 2500); };
  el.onpointermove = (e) => {
    if (e.pointerType !== 'mouse') return;
    if (e.clientY < 70 || e.clientY > window.innerHeight - 70) r.showBars();
    else if (!el.classList.contains('immersed')) r.hideSoon();
  };
  r.toggleFullscreen = (on = !r.fullscreen) => {
    r.fullscreen = on;
    invoke('set_fullscreen', { fullscreen: on }).catch((e) => toast(e));
  };
}

// ---------- progress and bookmarks ----------

function addProgress(r) {
  let timer = null;
  let last = Promise.resolve();
  // A partial list (downloads only) says nothing about the whole.
  r.percent = () => (r.partial ? -1 : readPart(r.index, r.strip ? r.page : spreadNow(r).at(-1), r.pages.length, r.chapters.length));
  r.save = () => {
    clearTimeout(timer);
    timer = null;
    if (r.silent || !r.pages.length) return Promise.resolve();
    const position = {
      manga: r.slim, chapterId: r.chapters[r.index].id, page: r.page, scroll: r.mode === 'webtoon' ? Math.min(Math.max(r.scroll, 0), 0.999) : 0,
      percent: r.percent(), chaptersCount: r.chapters.length,
    };
    // One after another: Rust runs commands side by side, and the last position has to win.
    last = last.then(() => invoke('save_progress', position)).catch((e) => log('warn', `progress: ${e}`));
    return last;
  };
  r.saveSoon = () => { timer ??= setTimeout(r.save, 600); };
  r.saveWaiting = () => { if (timer) r.save(); };
}

function addBookmarks(r) {
  let bookmarks = [];
  r.isMarked = () => bookmarks.some((b) => b.pageId === r.pages[r.page]?.id);
  r.readBookmarks = async () => {
    bookmarks = await invoke('manga_bookmarks', { mangaId: r.manga.id });
    if (!r.closed) r.updateBars();
  };
  r.toggleBookmark = async () => {
    const p = r.pages[r.page];
    if (!p) return;
    try {
      if (r.isMarked()) {
        await invoke('remove_bookmark', { mangaId: r.manga.id, pageId: p.id });
        toast('Bookmark removed');
      } else {
        const number = r.page + 1;
        await invoke('add_bookmark', { manga: r.slim, bookmark: {
          mangaId: r.manga.id, pageId: p.id, chapterId: r.chapters[r.index].id, page: r.page, scroll: 0,
          imageUrl: p.url, createdAt: Date.now(), percent: Math.max(r.percent(), 0),
        } });
        toast(`Page ${number} bookmarked`);
      }
      await r.readBookmarks();
    } catch (e) {
      toast(`Bookmark not saved: ${e}`, 6000);
    }
  };
}

// ---------- pages ----------

function addPages(r) {
  const lists = new Map(); // chapter id → promise of its pages
  r.loadPages = (i) => {
    const c = r.chapters[i];
    if (!lists.has(c.id)) {
      const p = invoke('pages', { chapter: c });
      p.catch(() => lists.delete(c.id)); // allow a retry
      lists.set(c.id, p);
    }
    return lists.get(c.id);
  };
  r.savePage = action(async () => {
    const p = r.pages[r.page];
    if (!p) return;
    const path = await invoke('save_page', { source: r.manga.source, url: p.url,
      name: `${shown(r.manga).title}, ${chapterName(r.chapters[r.index])}, page ${String(r.page + 1).padStart(3, '0')}` });
    if (path) toast(isAndroid ? 'Page saved' : `Saved to ${path}`, 5000);
  });

  let run = 0;
  /** Opens a chapter from scratch. `at` is a page index, or 'end'. */
  r.open = async (i, at = 0, within = 0) => {
    r.saveWaiting();
    run += 1;
    const mine = run;
    const late = () => mine !== run || r.closed;
    r.clearLayout();
    Object.assign(r, { index: i, page: 0, scroll: 0, pages: [] });
    r.updateBars();
    r.body.className = 'rbody';
    r.body.onclick = null;
    r.body.replaceChildren(h('div', { class: 'rstatus', role: 'status', text: 'Loading pages…' }));
    try {
      const pages = await r.loadPages(i);
      if (late()) return;
      if (!pages.length) throw new Error('This chapter has no pages.');
      r.pages = pages;
      r.page = at === 'end' ? pages.length - 1 : Math.min(at, pages.length - 1);
      r.scroll = within;
      if (!r.mode) r.mode = await detectMode(r, pages);
      if (late()) return;
      r.render();
      r.save();
    } catch (e) {
      if (late()) return;
      const again = () => r.open(i, at, within);
      r.showBars();
      r.body.replaceChildren(h('div', { class: 'rstatus' }, errorBox(e, browserButton(e, again), button('Try again', again))));
    }
  };
}

// ---------- layouts ----------

/**
 * The remembered layout, else a guess from tags and page shape. Port of
 * `DetectReaderModeUseCase` (page 30% in, ratio 1.8). Deviations: tags count as well,
 * because many sites cut strips into ordinary-looking slices.
 */
async function detectMode(r, pages) {
  const { id } = r.manga;
  const chosen = modeOf(r.own.mode) || localStorage.getItem(`mode:${id}`);
  if (chosen) return chosen;
  const fallback = prefs.get('pagedMode');
  if (fallback === 'webtoon' || hasStripTag(r.manga)) return 'webtoon';
  const known = localStorage.getItem(`strip:${id}`);
  if (known) return known === '1' ? 'webtoon' : fallback;
  const probe = new Image();
  const strip = await new Promise((resolve) => {
    probe.onload = () => resolve(isLong(probe.naturalWidth, probe.naturalHeight));
    probe.onerror = () => resolve(null);
    setTimeout(() => resolve(null), 8000);
    probe.src = pageUrl(r, pages[Math.round((pages.length - 1) * 0.3)]);
  });
  if (strip != null) localStorage.setItem(`strip:${id}`, strip ? '1' : '0');
  return strip ? 'webtoon' : fallback;
}

/** Layouts chosen before 2026-12-26 are in the page's own storage; backups need them in the library. */
export async function moveStoredLayouts() {
  for (const key of Object.keys(localStorage).filter((k) => k.startsWith('mode:'))) {
    const id = key.slice('mode:'.length);
    const cached = await invoke('cached_manga', { id });
    if (!cached) continue; // Never stored, so it has no settings either. `detectMode` still finds it.
    const own = await invoke('manga_prefs', { mangaId: id });
    if (!own.mode) await invoke('set_manga_prefs', { manga: { ...cached.manga, chapters: null }, prefs: { ...own, mode: modeId(localStorage.getItem(key)) } });
    localStorage.removeItem(key);
  }
}

function addLayouts(r) {
  r.clearLayout = () => {
    r.layout?.destroy();
    r.layout = null;
    r.strip = null;
  };
  r.render = () => {
    r.clearLayout();
    r.updateBars();
    if (r.mode === 'webtoon') r.layout = r.strip = showStrip(r);
    else r.layout = showPaged(r);
  };
  /** Another layout, remembered for this title. */
  r.chooseMode = (mode) => {
    r.own.mode = modeId(mode);
    r.saveOwn();
    localStorage.removeItem(`mode:${r.manga.id}`);
    if (mode === r.mode) return;
    Object.assign(r, { mode, zoom: 1, scroll: 0 });
    if (r.pages.length) r.render();
  };
  /** Runs a layout change without losing the reading position. */
  r.keepPlace = (change) => {
    const { index, page, scroll } = r;
    change();
    r.strip?.goTo(index, page, scroll);
  };
  r.setStripWidth = (px) => {
    const next = Math.min(Math.max(px, STRIP_MIN), STRIP_MAX);
    prefs.set('stripWidth', next);
    r.keepPlace(() => el.style.setProperty('--strip', `${next}px`));
  };
}

// ---------- moving ----------

function addMoves(r) {
  r.goPage = (page) => {
    if (page < 0 || page >= r.pages.length) return;
    if (r.strip) r.strip.goTo(r.index, page);
    else {
      r.page = page;
      r.render();
    }
    r.saveSoon();
  };
  r.goChapter = (delta, at = 0) => {
    const i = r.index + delta;
    if (i < 0 || i >= r.chapters.length) {
      toast(delta > 0 ? 'This is the latest chapter' : 'This is the first chapter');
      return;
    }
    r.open(i, at);
  };
}
