// Entry point: navigation, routing and start-up. Plain ES modules, no build step.
// Views fill the `root` element they are given; a view that finishes loading after the
// user has moved on writes into a detached root and is simply dropped.

import {
  PLACES, applyTheme, errorBox, h, icon, iconButton, invoke, isAndroid, isMac, isOn, isWindows, listen, loadPrefs, loadSettings, loadSources, log, pauseImages, plural, prefs,
  resumeImages, sourceTitle, state, toast,
} from './core.js';
import { APP_KEYS, showKeys } from './help.js';
import { glide, watchSwitches, watchTabs } from './motion.js';
import { viewBookmarks, viewHistory, viewLibrary } from './library.js';
import { viewSearch } from './search.js';
import { viewBrowse, viewSources } from './sources.js';
import { viewManga } from './manga.js';
import { viewDownloads, viewDownloaded } from './downloads.js';
import { viewUpdates } from './updates.js';
import { viewSettings } from './settings.js';
import { closeReader, moveStoredLayouts, readerBack } from './reader.js';
import { viewStats } from './stats.js';
import { viewSuggestions } from './suggestions.js';
import { passLock } from './lock.js';
import { autoUpdate } from './update.js';

const main = document.getElementById('main');
const nav = document.getElementById('nav');

// Android has Kotatsu's tabs and Downloads; search and settings are in the bar at the top.
const NAV = isAndroid ? ['history', 'library', 'sources', 'updates', 'downloads']
  : ['library', 'search', 'history', 'updates', 'sources', 'downloads', 'settings'];

// route → [view, highlighted nav item]
const routes = {
  library: [viewLibrary, 'library'],
  history: [viewHistory, 'history'],
  bookmarks: [viewBookmarks, 'history'],
  stats: [viewStats, 'history'],
  updates: [viewUpdates, 'updates'],
  sources: [viewSources, 'sources'],
  suggestions: [viewSuggestions, 'sources'],
  browse: [viewBrowse, 'sources'],
  search: [viewSearch, 'search'],
  manga: [viewManga, null],
  downloads: [viewDownloads, 'downloads'],
  downloaded: [viewDownloaded, 'downloads'],
  settings: [viewSettings, 'settings'],
};

nav.append(...NAV.map((name) =>
  h('a', { href: `#/${name}`, 'data-nav': name, onclick: isAndroid ? switchTab : null }, icon(name), h('span', { text: PLACES[name] }))));

/** Tabs take each other's place in the history, so Android's back button does not go through all of them again. */
function switchTab(e) {
  e.preventDefault();
  location.replace(e.currentTarget.getAttribute('href'));
}

const top = isAndroid ? h('header', { id: 'top' },
  h('a', { class: 'top-search', href: '#/search' }, icon('search'), h('span', { text: 'Search all sources' })),
  iconButton('settings', 'Settings', () => (location.hash = '#/settings'))) : null;
if (top) document.body.prepend(top);

// Search results and source listings survive opening a title and coming back.
const KEEP = ['browse', 'search'];
const kept = new Map();
let current = null;

/** Addresses that lead to the current page, the current one last. */
const trail = [];
function follow(hash) {
  if (trail.at(-2) === hash) trail.pop();
  else if (trail.at(-1) !== hash) trail.push(hash);
}

// Pages that are opened from others. The rest is one click away in the navigation.
const INNER = isAndroid ? ['manga', 'browse', 'search', 'settings'] : ['manga', 'browse'];
/** Leads to the page the user came from, and says which one that is. */
function backLink() {
  const [name, arg] = (trail.at(-2) || '').replace(/^#\/?/, '').split('/');
  const label = name === 'browse' ? sourceTitle(arg) : PLACES[name];
  // Without a page before this one, e.g. after a click on a notification, the library is the place to go.
  return h('a', { class: 'back', href: trail.at(-2) || '#/library', onclick: (e) => {
    if (trail.length < 2) return;
    e.preventDefault();
    history.back();
  } }, icon('back'), h('span', { text: trail.length < 2 ? PLACES.library : label || 'Back' }));
}

export async function route() {
  closeReader();
  const hash = location.hash || '#/library';
  log('info', `route ${hash}`);
  follow(hash);
  // Whoever moves with the keyboard in the navigation stays there.
  const inNav = nav.contains(document.activeElement);
  if (current) {
    current.scroll = main.scrollTop;
    current.focus = current.root.contains(document.activeElement) ? document.activeElement : null;
    pauseImages(current.root);
  }
  const [name, ...args] = hash.replace(/^#\/?/, '').split('/');
  const [view, highlight] = routes[name] || routes.library;
  const before = nav.querySelector('[aria-current]')?.getBoundingClientRect();
  if (highlight) {
    nav.querySelectorAll('a').forEach((a) => {
      if (a.dataset.nav === highlight) a.setAttribute('aria-current', 'page');
      else a.removeAttribute('aria-current');
    });
    glide(nav.querySelector('[aria-current]') || nav, before);
  }
  const saved = kept.get(hash);
  if (top) top.hidden = INNER.includes(name);
  if (saved && current?.name === 'manga') {
    current = saved;
    main.replaceChildren(saved.root);
    main.scrollTop = saved.scroll;
    resumeImages(saved.root);
    if (!inNav) (saved.focus?.isConnected ? saved.focus : main).focus({ preventScroll: true });
    return;
  }
  const root = h('div', { class: `view view-${name}` });
  current = { name, root, scroll: 0 };
  if (KEEP.includes(name)) {
    kept.delete(hash);
    kept.set(hash, current);
    if (kept.size > 4) kept.delete(kept.keys().next().value);
  }
  if (INNER.includes(name)) root.append(backLink());
  main.replaceChildren(root);
  main.scrollTop = 0;
  // The element that had the focus is gone; without this, Tab would start at the window's top.
  if (!inNav) main.focus({ preventScroll: true });
  try {
    await view(root, ...args.map(decodeURIComponent));
  } catch (e) {
    root.append(errorBox(e));
  }
}

export async function refreshBadge() {
  const count = await invoke('unread_updates');
  const link = nav.querySelector('[data-nav=updates]');
  link.querySelector('.badge')?.remove();
  if (count) link.append(h('b', { class: 'badge', 'aria-label': `${count} unread`, text: count > 99 ? '99+' : count }));
}

async function autoCheck() {
  const pause = Number(prefs.get('checkEvery')) * 3600 * 1000;
  if (!prefs.get('autoCheck') || Date.now() - prefs.get('lastAutoCheck') < pause) return;
  prefs.set('lastAutoCheck', Date.now());
  const result = await invoke('check_updates', { background: true });
  if (result.updated) toast(`${plural(result.updated, 'title has', 'titles have')} new chapters`);
}

async function autoSync() {
  const { connected, lastSync } = await invoke('sync_state');
  if (connected && Date.now() - (lastSync || 0) > 3600 * 1000) await invoke('sync_now');
}

async function autoSuggest() {
  const { enabled, updatedAt } = await invoke('suggestions');
  if (enabled && Date.now() - (updatedAt || 0) > 6 * 3600 * 1000) await invoke('refresh_suggestions', { background: true });
}

async function autoClean() {
  if (isOn('chapters_clear_auto')) await invoke('delete_read_chapters', { mangaId: null });
}

/** Goes on with downloads that closing the app interrupted, as Kotatsu does. */
async function resumeDownloads() {
  const jobs = (await invoke('download_jobs')).filter((j) => j.status === 'interrupted').reverse(); // Oldest first.
  for (const { id } of jobs) await invoke('retry_download', { id });
  if (jobs.length) toast(`Going on with ${plural(jobs.length, 'download')}`);
}

const autoBackup = () => invoke('auto_backup', { now: false });

/** Reminds the user that nothing they read is remembered. */
function showPrivate() {
  const bar = top || nav;
  bar.querySelector('.private')?.remove();
  if (isOn('incognito')) bar.append(h('a', { class: 'private', href: '#/settings', title: 'Nothing you read is remembered. Change this under Privacy.' }, icon('private'), h('span', { text: 'Private' })));
}

/** Opens the search page, or goes to its field when it is open already. */
function goSearch() {
  const input = current?.name === 'search' && current.root.querySelector('.search input');
  if (!input) location.hash = '#/search';
  else {
    input.focus();
    input.select();
  }
}

/** Keys that work on every page. The reader has its own, see reader/keys.js. */
function onKey(e) {
  if (!document.getElementById('reader').hidden || document.querySelector('dialog[open]')) return;
  const command = isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
  if (command && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'k') {
    e.preventDefault();
    return goSearch();
  }
  // Edge WebView goes back by itself.
  if (!isWindows && (isMac ? command && e.key === '[' : e.altKey && !command && e.key === 'ArrowLeft') && trail.length > 1) {
    e.preventDefault();
    return history.back();
  }
  if (e.ctrlKey || e.metaKey || e.altKey || e.target.matches?.('input, select, textarea')) return;
  if (e.key === '/') {
    e.preventDefault();
    goSearch();
  } else if (e.key === '?') showKeys(APP_KEYS);
}

/** Android's back button, called by `MainActivity`. Answers whether there was something to close or to go back to. */
window.rustatsuBack = () => {
  const open = [...document.querySelectorAll('dialog[open]')].at(-1);
  if (open) open.close();
  // A menu closes when something else is touched.
  else if (document.querySelector('.menu:not([inert])')) document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
  else if (!document.getElementById('lock') && !document.getElementById('reader').hidden) readerBack();
  else if (document.getElementById('lock') || NAV.includes(current?.name)) return false;
  else if (trail.length > 1) history.back();
  else location.replace('#/library');
  return true;
};

// Forward UI errors to the Rust log is done in boot.js, before this module loads.
applyTheme();
watchSwitches();
watchTabs(main);
await passLock();
window.addEventListener('hashchange', route);
document.addEventListener('keydown', onKey);
// The button at the side of the mouse; Edge WebView goes back by itself here too.
if (!isWindows) window.addEventListener('mouseup', (e) => { if (e.button === 3 && trail.length > 1) history.back(); });
window.addEventListener('badge', () => refreshBadge().catch(() => {}));
listen('navigate', (e) => { location.hash = e.payload; }).catch((e) => log('error', e));
listen('tracker', (e) => e.payload.finished && refreshBadge()).catch((e) => log('error', e));

window.addEventListener('setting', showPrivate);

const [start, overrides] = await Promise.all([invoke('start_route'), invoke('title_overrides'), loadSources(), loadSettings().then(loadPrefs)]);
state.overrides = overrides;
showPrivate();
if (start && start !== location.hash) location.hash = start;
else if (!location.hash) location.hash = '#/library';
else route();
refreshBadge().catch(() => {});
// Kotatsu checks in the background; here the check repeats while the app stays open.
// Sync comes first, so the check knows the titles added elsewhere.
async function backgroundCheck() {
  // On its own, because the download may take a while.
  autoUpdate().catch((e) => log('warn', `update: ${e}`));
  for (const task of [autoSync, autoCheck, autoSuggest, autoClean, autoBackup]) {
    await task().catch((e) => log('warn', `${task.name}: ${e}`));
  }
}
moveStoredLayouts().catch((e) => log('warn', `layouts: ${e}`));
resumeDownloads().catch((e) => log('warn', `downloads: ${e}`));
backgroundCheck();
setInterval(backgroundCheck, 15 * 60 * 1000);
