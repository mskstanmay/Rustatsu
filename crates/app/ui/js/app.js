// Entry point: navigation, routing and start-up. Plain ES modules, no build step.
// Views fill the `root` element they are given; a view that finishes loading after the
// user has moved on writes into a detached root and is simply dropped.

import {
  applyTheme, errorBox, h, icon, invoke, isOn, listen, loadPrefs, loadSettings, loadSources, log, pauseImages, plural, prefs, resumeImages, state, toast,
} from './core.js';
import { viewBookmarks, viewHistory, viewLibrary } from './library.js';
import { viewBrowse, viewSearch, viewSources } from './sources.js';
import { viewManga } from './manga.js';
import { viewDownloads, viewDownloaded } from './downloads.js';
import { viewUpdates } from './updates.js';
import { viewSettings } from './settings.js';
import { closeReader, moveStoredLayouts } from './reader.js';
import { viewStats } from './stats.js';
import { viewSuggestions } from './suggestions.js';
import { passLock } from './lock.js';

const main = document.getElementById('main');
const nav = document.getElementById('nav');

const NAV = [
  ['library', 'Library'], ['history', 'History'], ['updates', 'Updates'],
  ['sources', 'Sources'], ['downloads', 'Downloads'], ['settings', 'Settings'],
];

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
  search: [viewSearch, 'sources'],
  manga: [viewManga, null],
  downloads: [viewDownloads, 'downloads'],
  downloaded: [viewDownloaded, 'downloads'],
  settings: [viewSettings, 'settings'],
};

nav.append(...NAV.map(([name, label]) =>
  h('a', { href: `#/${name}`, 'data-nav': name }, icon(name), h('span', { text: label }))));

// Search results and source listings survive opening a title and coming back.
const KEEP = ['browse', 'search'];
const kept = new Map();
let current = null;

export async function route() {
  closeReader();
  const hash = location.hash || '#/library';
  log('info', `route ${hash}`);
  // Whoever moves with the keyboard in the navigation stays there.
  const inNav = nav.contains(document.activeElement);
  if (current) {
    current.scroll = main.scrollTop;
    current.focus = current.root.contains(document.activeElement) ? document.activeElement : null;
    pauseImages(current.root);
  }
  const [name, ...args] = hash.replace(/^#\/?/, '').split('/');
  const [view, highlight] = routes[name] || routes.library;
  if (highlight) {
    nav.querySelectorAll('a').forEach((a) => {
      if (a.dataset.nav === highlight) a.setAttribute('aria-current', 'page');
      else a.removeAttribute('aria-current');
    });
  }
  const saved = kept.get(hash);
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

const autoBackup = () => invoke('auto_backup', { now: false });

/** Reminds the user that nothing they read is remembered. */
function showPrivate() {
  nav.querySelector('.private')?.remove();
  if (isOn('incognito')) nav.append(h('a', { class: 'private', href: '#/settings', title: 'Nothing you read is remembered. Change this under Privacy.' }, icon('private'), h('span', { text: 'Private' })));
}

// Forward UI errors to the Rust log is done in boot.js, before this module loads.
applyTheme();
await passLock();
window.addEventListener('hashchange', route);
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
  for (const task of [autoSync, autoCheck, autoSuggest, autoClean, autoBackup]) {
    await task().catch((e) => log('warn', `${task.name}: ${e}`));
  }
}
moveStoredLayouts().catch((e) => log('warn', `layouts: ${e}`));
backgroundCheck();
setInterval(backgroundCheck, 15 * 60 * 1000);
