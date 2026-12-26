// Shared helpers. No layout decisions live here, so a touch UI can reuse this file.
// Remote text is always inserted with textContent (never innerHTML).

export * from './format.js';
import { plural, siteProblem, withoutMarkdown } from './format.js';
import { fold, onHold, unfold } from './motion.js';

const { invoke: rawInvoke, convertFileSrc } = window.__TAURI__.core;

/** An error from Rust. `browser` says how to open the site if that may help. */
class CommandError extends Error {
  constructor({ message, browser }) {
    super(message);
    this.browser = browser;
  }
  toString() { return this.message; }
}

export const invoke = (command, args) => rawInvoke(command, args).catch((e) => {
  throw e?.message ? new CommandError(e) : e;
});
export const listen = window.__TAURI__.event.listen;

export const log = (level, message) =>
  invoke('frontend_log', { level, message: String(message) }).catch(() => {});

/** The system the app runs on. Only for the names of keys and for what its webview cannot do. */
export const isMac = /Mac/.test(navigator.platform);
export const isWindows = /Win/.test(navigator.platform);
/** Phones and tablets: operated with fingers, and some features need the system's help or do not exist. */
export const isAndroid = /Android/.test(navigator.userAgent);
document.documentElement.classList.toggle('touch', isAndroid);
export const DEVICE = isAndroid ? 'this device' : 'this computer';
/** Names of the main pages. Android has those of Kotatsu. */
export const PLACES = {
  library: 'Library', search: 'Search', history: 'History', bookmarks: 'Bookmarks', stats: 'Reading time', updates: 'Updates',
  sources: 'Sources', suggestions: 'Suggestions', downloads: 'Downloads', downloaded: 'Downloads', settings: 'Settings',
  ...isAndroid && { library: 'Favourites', updates: 'Feed', sources: 'Explore' },
};

// ---------- DOM ----------

// The bundled fonts cover Latin-1. A title in another script switches to the system
// font as a whole, so words never mix two typefaces.
const NEEDS_SYSTEM_FONT = /[^\u0000-\u00ff\u2010-\u203a\u2605\u2606]/;

export function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue;
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'class') el.className = v;
    else if (k === 'text') setText(el, v);
    else if (k === 'value') el.value = v;
    else el.setAttribute(k, v === true ? '' : v);
  }
  el.append(...children.flat(Infinity).filter((c) => c != null && c !== false));
  // A select only accepts a value once its options exist.
  if (tag === 'select' && attrs.value != null) el.value = attrs.value;
  return el;
}

export function setText(el, text) {
  el.textContent = text;
  el.classList.toggle('sys', NEEDS_SYSTEM_FONT.test(el.textContent));
}

// 24px stroke icons.
const ICONS = {
  library: 'M5 4v16M9 4v16M13 5l5 14.5',
  history: 'M4 12a8 8 0 1 0 2.6-5.9M4 4v4h4M12 8v4.5l3 2',
  help: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM9.500 9.500a2.500 2.500 0 1 1 3.500 2.300c-.7.3-1 .8-1 1.700M12 16.500h.01',
  updates: 'M6 17V11a6 6 0 0 1 12 0v6l1.5 2h-15zM10 21h4',
  sources: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c3 3 3.5 6 3.5 9s-.5 6-3.5 9c-3-3-3.5-6-3.5-9S9 6 12 3',
  downloads: 'M12 4v11M7.5 11l4.5 4.5 4.5-4.5M5 20h14',
  settings: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 4.8v4.4M9 14.8v4.4',
  search: 'M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13zM15.5 15.5L20 20',
  close: 'M6 6l12 12M18 6L6 18',
  back: 'M14.5 5l-7 7 7 7',
  forward: 'M9.5 5l7 7-7 7',
  grip: 'M9 6h.01M9 12h.01M9 18h.01M15 6h.01M15 12h.01M15 18h.01',
  star: 'M12 4l2.4 5 5.6.7-4.1 3.8 1.1 5.5-5-2.8-5 2.8 1.1-5.5L4 9.7l5.6-.7z',
  bookmark: 'M7 4h10v16l-5-4-5 4z',
  list: 'M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01',
  tune: 'M5 4v6M5 14v6M12 4v3M12 11v9M19 4v9M19 17v3M3 12h4M10 9h4M17 15h4',
  fullscreen: 'M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5',
  more: 'M5 12h.01M12 12h.01M19 12h.01',
  flag: 'M6 21V4M6 5h11l-2.500 4L17 13H6',
  check: 'M5 12.500l4.500 4.500L19 7.500',
  trash: 'M5 7h14M10 4h4M7 7l1 13h8l1-13',
  external: 'M14 4h6v6M20 4l-9 9M18 14v6H4V6h6',
  pin: 'M9 4h6l-.5 6 3 3.500h-11l3-3.500zM12 13.500V21',
  renew: 'M19 12a7 7 0 1 1-2.200-5.100M19 4v4h-4',
  swap: 'M5 8h13l-3.500-3.500M19 16H6l3.500 3.500',
  filter: 'M4 6h16M7 12h10M10 18h4',
  shuffle: 'M4 7h3l10 10h3M4 17h3l3-3M14 10l3-3h3M18 4.500L20.500 7 18 9.500M18 14.500l2.500 2.500-2.500 2.500',
  up: 'M6 14.500l6-6 6 6',
  down: 'M6 9.500l6 6 6-6',
  edit: 'M5 19l1-4L16 5l3 3L9 18z',
  grid: 'M4 4h6v7H4zM14 4h6v7h-6zM4 15h6v5H4zM14 15h6v5h-6z',
  folder: 'M3 19V5.500h6l2 2.500h8v3M3 19l3-8h15.500L19 19z',
  save: 'M12 4v9M8 9.500l4 4 4-4M4 15v5h16v-5',
  play: 'M7 5l12 7-12 7z',
  private: 'M4 9l2-1 1-4h10l1 4 2 1M8 13a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM16 13a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM11 16h2',
  hide: 'M4 4l16 16M9.500 5.500A10 10 0 0 1 21 12a14 14 0 0 1-2.500 3.300M6 7.500A14 14 0 0 0 3 12c2 4 5 6.500 9 6.500a9 9 0 0 0 4-1',
  refresh: 'M20 12a8 8 0 1 1-2.600-5.900M20 4v4h-4',
};

export function icon(name) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('class', `icon icon-${name}`);
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(ns, 'path');
  path.setAttribute('d', ICONS[name]);
  svg.append(path);
  return svg;
}

export function iconButton(name, label, onclick, attrs = {}) {
  return h('button', { ...attrs, class: `icon-btn ${attrs.class || ''}`, 'aria-label': label, title: label, onclick }, icon(name));
}

export function button(label, onclick, { kind = '', iconName, ...attrs } = {}) {
  return h('button', { class: kind, onclick, ...attrs }, iconName ? icon(iconName) : null, h('span', { text: label }));
}

/** Runs an async action from a button: disabled while it runs, errors become a toast. */
export function action(fn) {
  return async (e) => {
    const el = e.currentTarget;
    e.stopPropagation();
    if (el) el.disabled = true;
    try {
      await fn(e);
    } catch (err) {
      toast(errorText(err), 6000);
    } finally {
      if (el) el.disabled = false;
    }
  };
}

/**
 * Makes `el` a button for something that cannot be undone. It has to be kept pressed; a short press says so and what
 * would happen. The keyboard and screen readers get a question instead.
 */
export function holdButton(el, { title, text, confirm }, run) {
  let byPointer = false;
  const go = async () => {
    el.disabled = true;
    try {
      await run();
    } catch (err) {
      toast(errorText(err), 6000);
    } finally {
      el.disabled = false;
    }
  };
  el.classList.add('hold');
  el.title = `${el.getAttribute('aria-label') || el.textContent}: keep pressed`;
  el.addEventListener('pointerdown', () => { byPointer = true; });
  onHold(el, go, () => toast(`${text} Keep the button pressed to do it.`, 5000));
  el.addEventListener('click', async (e) => {
    e.preventDefault(); // Some of these buttons are inside a heading that opens and closes.
    e.stopPropagation();
    if (!byPointer && await askConfirm(title, text, confirm)) await go();
    byPointer = false;
  });
  return el;
}

const toastEl = document.getElementById('toast');
/** Short message. `undo` adds a button that runs it. */
export function toast(msg, ms = 3500, undo = null) {
  // Everything outside an open dialog is covered by it and cannot be used.
  const host = [...document.querySelectorAll('dialog[open]')].at(-1) || document.body;
  if (toastEl.parentNode !== host) host.append(toastEl);
  setText(toastEl, msg);
  if (undo) toastEl.append(button('Undo', action(async () => { toastEl.hidden = true; await undo(); })));
  toastEl.hidden = false;
  clearTimeout(toast.t);
  toast.t = setTimeout(() => (toastEl.hidden = true), ms);
}

/** Sources whose website the user has opened since the app started. */
const visited = new Set();

const rawText = (e) => e?.message ?? String(e);

/** Technical parser errors → what happened and what to do. `errorBox` shows the technical text folded away. */
export function errorText(e) {
  const s = rawText(e);
  if (e?.browser && isAndroid) return 'This website wants a browser check or a login. Rustatsu cannot do that on Android yet.';
  if (e?.browser?.login) return 'This website only shows this to people who are logged in.';
  if (visited.has(e?.browser?.source)) return 'You opened this website, but it still refuses Rustatsu. It may not let apps in at all.';
  if (e?.browser?.challenge) return 'The website wants to check your browser first. Open it, do what it asks, and Rustatsu continues from there.';
  if (e?.browser) return 'The website refused this request. Opening it once in a browser window may help.';
  return siteProblem(s) || s;
}

export function errorBox(e, ...actions) {
  const [text, technical] = [errorText(e), rawText(e)];
  return h('div', { class: 'error', role: 'alert' }, h('p', { text }),
    text === technical ? null : h('details', {}, h('summary', { text: 'Details' }), h('p', { text: technical })), actions.some(Boolean) ? h('div', { class: 'actions' }, actions) : null);
}

/** Opens a website in the app's browser window; resolves once the user is done there. */
export async function openBrowser(browser) {
  toast(browser.login ? 'Log in on the website, then close its window.'
    : browser.challenge ? 'Do what the website asks, then close its window.'
      : 'See whether the website opens, then close its window.', 6000);
  const { passed } = await invoke('open_browser', browser);
  toastEl.hidden = true;
  return passed;
}

/** Button that opens the website an error came from and then retries, or null. */
export function browserButton(e, retry) {
  if (!e?.browser || isAndroid) return null;
  return button(e.browser.login ? 'Log in' : 'Open website', action(async () => {
    await openBrowser(e.browser);
    if (!e.browser.login) visited.add(e.browser.source);
    retry();
  }), { kind: 'primary', iconName: 'external' });
}

export function empty(title, text, ...actions) {
  return h('div', { class: 'empty' }, h('h2', { text: title }), h('p', { text }), actions.length ? h('div', { class: 'actions' }, actions) : null);
}

/** So that everything that waits for something shimmers in step, whenever it was added. */
const inStep = () => `animation-delay:-${Math.round(performance.now() % 1600)}ms`;
const bone = (kind) => h('div', { class: `bone bone-${kind}`, style: inStep() });
const BONES = {
  card: () => h('div', { class: 'card', 'aria-hidden': 'true' }, h('div', { class: 'card-cover' }, bone('cover')), h('div', { class: 'card-text' }, bone('line'), bone('short'))),
  row: () => h('div', { class: 'bone-row', 'aria-hidden': 'true' }, bone('line'), bone('short')),
};
/** Grey shapes in the places of what is still loading: `card` or `row`. */
export const bones = (kind, count) => Array.from({ length: count }, BONES[kind]);
/** The same as a block of its own, with a text for screen readers. */
export const skeleton = (kind, count, text = 'Loading…', layout = '') =>
  h('div', { class: 'skeleton', role: 'status', 'aria-label': text }, h('div', { class: layout }, bones(kind, count)));
/** Marks what takes the place of a skeleton, one after the other. */
export function arrive(items) {
  items.forEach((el, i) => {
    el.classList.add('arrive');
    el.style.setProperty('--nth', Math.min(i, 16));
  });
  return items;
}

export const loading = (text = 'Loading…') => h('div', { class: 'loading', role: 'status', text });

// ---------- settings ----------

/** A labelled control with an optional explanation. */
export const field = (label, hint, control) => h('div', { class: 'field' },
  h('label', {}, h('span', { class: 'field-label', text: label }), hint ? h('span', { class: 'muted', text: hint }) : null, control));

export async function saveSetting(key, value) {
  await invoke('set_app_setting', { key, value });
  if (value == null) delete state.settings[key];
  else state.settings[key] = value;
  window.dispatchEvent(new CustomEvent('setting', { detail: key }));
}

/** Loads the settings kept in the library database into `state.settings`. */
export async function loadSettings() {
  state.settings = await invoke('app_settings');
  return state.settings;
}
export const isOn = (key) => state.settings[key] === 'true';

/** Choice between `[value, label]` pairs, kept in the library database. */
export function settingChoice(values, key, options, onchange) {
  return h('select', { value: values[key] ?? options[0][0], onchange: action(async (e) => {
    const { value } = e.target;
    await saveSetting(key, value === options[0][0] ? null : value);
    onchange?.();
  }) }, options.map(([v, t]) => h('option', { value: v, text: t })));
}

/** Asks for one folder, beginning in `start`; null if the user cancels. */
export const pickFolder = async (title, start = null) => (await invoke('pick_paths', { kind: 'folder', title, start }))[0] ?? null;

/** Checkbox for a setting kept in the library database. */
export function settingToggle(values, key, fallback) {
  return h('input', { type: 'checkbox', checked: (values[key] ?? String(fallback)) === 'true',
    onchange: action((e) => saveSetting(key, String(e.target.checked))) });
}

/** Text setting, saved when the user leaves the field. */
export function settingInput(values, key, attrs = {}) {
  return h('input', { type: 'text', autocomplete: 'off', value: values[key] || '', ...attrs,
    onchange: action(async (e) => { await saveSetting(key, e.target.value.trim() || null); toast('Saved'); }) });
}

// ---------- dialogs ----------

/** Modal dialog. `build(close)` returns the content; resolves with close(value). */
export function dialog(title, build) {
  return new Promise((resolve) => {
    let result;
    const el = h('dialog', { 'aria-label': title });
    const close = (value) => { result = value; el.close(); };
    el.append(h('h2', { text: title }), ...[build(close)].flat());
    el.addEventListener('close', () => {
      if (el.contains(toastEl)) document.body.append(toastEl);
      el.remove();
      resolve(result);
    });
    el.addEventListener('click', (e) => e.target === el && close());
    document.body.append(el);
    el.showModal();
  });
}

export function askText(title, { value = '', label, confirm }) {
  return dialog(title, (close) => {
    const input = h('input', { type: 'text', value, 'aria-label': label, required: true });
    queueMicrotask(() => input.select());
    return h('form', { class: 'stack', onsubmit: (e) => { e.preventDefault(); close(input.value.trim()); } },
      input,
      h('div', { class: 'actions end' }, button('Cancel', () => close(), { type: 'button' }), button(confirm, null, { kind: 'primary' })));
  });
}

export function askConfirm(title, text, confirm) {
  return dialog(title, (close) => [
    h('p', { text }),
    h('div', { class: 'actions end' }, button('Cancel', () => close(false)), button(confirm, () => close(true), { kind: 'primary' }))]);
}

/** Popup menu under a button. `items`: [label, onselect] pairs. */
export function menuButton(trigger, items) {
  const wrap = h('div', { class: 'menu-wrap' }, trigger);
  let menu;
  const close = () => { if (menu) fold(menu); menu = null; document.removeEventListener('pointerdown', outside, true); };
  const outside = (e) => !wrap.contains(e.target) && close();
  trigger.setAttribute('aria-haspopup', 'menu');
  trigger.addEventListener('click', (e) => {
    e.stopPropagation();
    if (menu) return close();
    menu = h('div', { class: 'menu', role: 'menu' }, items().map(([label, fn]) =>
      h('button', { role: 'menuitem', text: label, onclick: (ev) => { close(); action(fn)(ev); } })));
    wrap.append(menu);
    unfold(menu, trigger);
    menu.firstElementChild?.focus();
    document.addEventListener('pointerdown', outside, true);
  });
  wrap.addEventListener('keydown', (e) => {
    if (!menu) return;
    if (e.key === 'Escape') { e.stopPropagation(); close(); trigger.focus(); }
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (step) {
      e.preventDefault();
      const all = [...menu.children];
      all[(all.indexOf(document.activeElement) + step + all.length) % all.length].focus();
    }
  });
  return wrap;
}

// ---------- preferences ----------

const DEFAULTS = {
  theme: 'system', pagedMode: 'ltr', fit: 'screen', stripWidth: 800,
  autoCheck: true, checkEvery: '6', lastAutoCheck: 0, showAdult: true, lang: null, statsPeriod: '30',
  historySort: 'LAST_READ', allSort: 'NEWEST', listMode: 'grid', gridSize: 148, showAll: true, related: true, readingTime: true, searches: [],
  doublePages: 'off', crop: false, stripGaps: false, readerBackground: 'black', readerInfo: false, readerFullscreen: isAndroid,
  scrollSpeed: 30, keepAwake: true, readerKnown: false, volumeKeys: false,
};
/** What stays on this computer: it is private, or means nothing elsewhere. */
const LOCAL_PREFS = ['searches', 'lastAutoCheck'];
const PREFS_KEY = 'ui_prefs';
let stored = {};
/** Reads stored preferences; anything but a JSON object is ignored. */
function parsePrefs(json) {
  try {
    const value = JSON.parse(json);
    return value && typeof value === 'object' && !Array.isArray(value) ? value : {};
  } catch {
    return {};
  }
}
stored = parsePrefs(localStorage.getItem('prefs'));

const sharedPrefs = () => JSON.stringify(Object.fromEntries(Object.entries(stored).filter(([key]) => !LOCAL_PREFS.includes(key))));
let prefsTimer = null;
/** Keeps the preferences in the library database, which backups are made from. */
function savePrefs() {
  clearTimeout(prefsTimer);
  prefsTimer = null;
  const value = sharedPrefs();
  if (value === state.settings[PREFS_KEY]) return Promise.resolve();
  state.settings[PREFS_KEY] = value;
  return invoke('set_app_setting', { key: PREFS_KEY, value }).catch((e) => log('warn', `preferences: ${e}`));
}
window.addEventListener('pagehide', () => prefsTimer && savePrefs());

/**
 * Preferences of the page. The library database has them all; the copy in the page's own storage
 * is there to draw the first screen, and the password screen, in the right colours.
 */
export const prefs = {
  get: (key) => stored[key] ?? DEFAULTS[key],
  set(key, value) {
    if (value == null) delete stored[key];
    else stored[key] = value;
    localStorage.setItem('prefs', JSON.stringify(stored));
    if (LOCAL_PREFS.includes(key)) return;
    clearTimeout(prefsTimer); // Sliders change many times a second.
    prefsTimer = setTimeout(savePrefs, 300);
  },
};

/** Takes the preferences from the database, at launch and after importing a backup. */
export async function loadPrefs() {
  const json = state.settings[PREFS_KEY];
  // Before 2026-12-26 they were only in the page's own storage.
  if (json == null) return savePrefs();
  const own = Object.fromEntries(LOCAL_PREFS.filter((key) => key in stored).map((key) => [key, stored[key]]));
  stored = { ...parsePrefs(json), ...own };
  localStorage.setItem('prefs', JSON.stringify(stored));
  applyTheme();
}

export function applyTheme() {
  const theme = prefs.get('theme');
  if (theme === 'system') delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  document.documentElement.dataset.list = prefs.get('listMode');
  document.documentElement.style.setProperty('--card', `${prefs.get('gridSize')}px`);
  colourBars();
}

/** Android's own bars take the colour of the page next to them. The reader is black up to the edges. */
export function colourBars() {
  if (!isAndroid) return;
  const reading = !document.getElementById('reader').hidden;
  const colour = reading ? '#000000' : getComputedStyle(document.documentElement).getPropertyValue('--rail').trim();
  const dark = reading || getComputedStyle(document.documentElement).colorScheme !== 'light';
  invoke('colour_system_bars', { colour, dark }).catch((e) => log('warn', `system bars: ${e}`));
}
if (isAndroid) matchMedia('(prefers-color-scheme: light)').addEventListener('change', colourBars);

// ---------- model helpers ----------

/** Image URL proxied through Rust so the source's headers (Referer etc.) are sent. */
export function img(source, url) {
  if (!url || url.startsWith('data:')) return url || '';
  return convertFileSrc(`${source}|${url}`, 'rimg');
}

/** A title as the user wants to see it. Only for display: the original goes to Rust. */
export function shown(manga) {
  const own = state.overrides[manga.id];
  if (!own) return manga;
  return {
    ...manga, title: own.title || manga.title, contentRating: own.contentRating || manga.contentRating,
    coverUrl: own.coverUrl || manga.coverUrl, largeCoverUrl: own.coverUrl ? null : manga.largeCoverUrl,
  };
}
export const isAdultTitle = (manga) => shown(manga).contentRating === 'ADULT';

/** Cover image; a title card takes its place when the image is missing or dead. */
export function cover(original, { large = false } = {}) {
  const manga = shown(original);
  const box = h('div', { class: 'cover waiting', style: inStep() });
  const urls = [large && manga.largeCoverUrl, manga.coverUrl].filter(Boolean);
  const next = () => {
    const url = urls.shift();
    if (!url) {
      box.classList.add('blank');
      box.classList.remove('waiting');
      box.replaceChildren(h('span', { text: manga.title }));
      return;
    }
    const el = h('img', { alt: '', loading: 'lazy', decoding: 'async', draggable: 'false' });
    el.addEventListener('load', () => { el.classList.add('ready'); box.classList.remove('waiting'); });
    el.addEventListener('error', next);
    el.src = img(manga.source, url);
    box.replaceChildren(el);
  };
  next();
  return box;
}

/**
 * The webview loads six images at a time, and covers of dead sites keep a slot for up to
 * 20 seconds. Pages out of view give theirs up, so what the user looks at loads first.
 */
export function pauseImages(root) {
  root?.querySelectorAll('img[src]').forEach((el) => {
    if (el.complete) return;
    el.dataset.src = el.src;
    el.removeAttribute('src');
  });
}
export function resumeImages(root) {
  root?.querySelectorAll('img[data-src]').forEach((el) => {
    el.src = el.dataset.src;
    delete el.dataset.src;
  });
}

/** Description from a website, in HTML or Markdown → plain text with paragraph breaks. */
export function htmlToText(html) {
  if (!html) return '';
  const doc = new DOMParser().parseFromString(`<div>${html}</div>`, 'text/html');
  doc.querySelectorAll('br').forEach((b) => b.replaceWith('\n'));
  doc.querySelectorAll('p, div, li').forEach((p) => p.append('\n'));
  return withoutMarkdown((doc.body.textContent || '').replace(/[ \t\u00a0]+/g, ' ').replace(/ ?\n ?/g, '\n')).replace(/\n{3,}/g, '\n\n').trim();
}

// ---------- shared state ----------

export const state = {
  sources: [],
  /** Titles seen in lists, so details open without another lookup. */
  manga: new Map(),
  /** Title being moved to another source, set by "Find on other sources". */
  replacing: null,
  /** Settings kept in the library database, see `loadSettings`. */
  settings: {},
  /** Names, covers and ratings the user gave titles, by title id. */
  overrides: {},
  /** Filter to open a source with, set by the title page: `{ source, filter }`. */
  browse: null,
};

export async function loadSources() {
  if (!state.sources.length) state.sources = await invoke('sources');
  return state.sources;
}

/** Titles without a website: files the user added. */
export const LOCAL = 'LOCAL';
const LOCAL_SOURCE = { name: LOCAL, title: `On ${DEVICE}`, locale: '', contentType: 'MANGA', isBroken: false, needsBrowser: false };
export const sourceInfo = (name) => (name === LOCAL ? LOCAL_SOURCE : state.sources.find((s) => s.name === name));

/** Display name; enum-style names of unported sources become readable ("Comick Fun"). */
export const sourceTitle = (name) =>
  sourceInfo(name)?.title || name.toLowerCase().split('_').map((w) => w.charAt(0).toUpperCase() + w.slice(1)).join(' ');

export function openManga(manga) {
  state.manga.set(manga.id, manga);
  location.hash = `#/manga/${manga.id}`;
}

/** Entry of a cover grid or list. `item` is a title or `{ manga, percent, newChapters, pinned }`. */
export function mangaCard(item) {
  const original = item.manga || item;
  const manga = shown(original);
  const { percent, newChapters, pinned } = item.manga ? item : {};
  const note = [item.manga ? sourceTitle(manga.source) : null, ...(manga.tags || []).slice(0, 5).map((t) => t.title)].filter(Boolean).join(', ');
  return h('a', { class: 'card', href: `#/manga/${manga.id}`, title: manga.title, onclick: () => state.manga.set(manga.id, original) },
    h('div', { class: 'card-cover' }, cover(original),
      newChapters > 0 ? h('span', { class: 'new-count', 'aria-label': plural(newChapters, 'new chapter'), text: newChapters }) : null,
      pinned ? h('span', { class: 'pinned', title: 'Pinned' }, icon('pin')) : null,
      percent > 0 ? h('div', { class: 'progress', 'aria-label': `${Math.round(percent * 100)}% read` }, h('div', { style: `width:${percent * 100}%` })) : null),
    h('div', { class: 'card-text' },
      h('div', { class: 'card-title', text: manga.title || manga.url }),
      h('div', { class: 'card-note', text: percent >= 0.005 ? `${Math.round(percent * 100)}% read. ${note}` : note })));
}

export const mangaGrid = (items) => h('div', { class: 'grid' }, items.map(mangaCard));

/** Chapters already downloaded for a title, by chapter id. */
export async function downloadedChapters(mangaId) {
  const local = (await invoke('local_downloads')).find((m) => m.id === mangaId);
  return new Map((local?.chapters || []).map((c) => [c.id, c]));
}

/** Copies of a title's chapters on this computer. */
export const localTitle = async (mangaId) => (await invoke('local_downloads')).find((m) => m.id === mangaId);

// ---------- search ----------

const LINK = /^(https?:\/\/|kotatsu:\/\/|www\.)\S+$/i;

export function rememberSearch(query) {
  if (isOn('incognito')) return;
  prefs.set('searches', [query, ...prefs.get('searches').filter((q) => q !== query)].slice(0, 30));
}

/** Form that searches every source, or opens the title at a pasted web address. */
export function searchForm(value = '', onsearch = null, { large = false } = {}) {
  const id = 'recent-searches';
  const input = h('input', { type: 'search', value, list: id, placeholder: 'Search all sources, or paste a link', 'aria-label': 'Search all sources', title: large ? null : 'Search all sources' });
  const recent = h('datalist', { id }, prefs.get('searches').map((q) => h('option', { value: q })));
  // Outside the search page the field is rolled up in its icon until it is used (`.unroll`).
  return h('form', { class: large ? 'search large' : 'search unroll', role: 'search', onsubmit: (e) => {
    e.preventDefault();
    const query = input.value.trim();
    if (!query) return;
    if (LINK.test(query)) return openLink(query);
    rememberSearch(query);
    if (onsearch) return onsearch(query);
    state.replacing = null;
    location.hash = `#/search/${encodeURIComponent(query)}`;
  } }, large ? null : icon('search'), input, recent, large ? button('Search', null, { iconName: 'search', kind: 'primary' }) : null);
}

async function openLink(link) {
  toast('Looking for the title at this address…', 60000);
  try {
    openManga(await invoke('open_link', { link }));
    toastEl.hidden = true;
  } catch (e) {
    toast(errorText(e), 8000);
  }
}

/** Draws the current page again, after a change that affects all of it. */
export const reload = () => window.dispatchEvent(new HashChangeEvent('hashchange'));
