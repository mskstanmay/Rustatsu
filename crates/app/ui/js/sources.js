// Source list, and browsing one source. Searching all of them is in search.js.

import {
  PLACES, action, arrive, askText, bones, browserButton, button, empty, errorBox, h, holdButton, iconButton, invoke, isAdultTitle, isAndroid, isOn, languageName,
  loadSources, mangaCard, openBrowser, openManga, plural, prefs, searchForm, sentence, sourceTitle, state, toast,
} from './core.js';
import { elasticPull } from './motion.js';

const main = document.getElementById('main');
const language = (s) => (s.locale || '').replace('_', '-');

/** Languages offered by the sources, most sources first. */
function languages(sources) {
  const count = new Map();
  for (const s of sources) count.set(language(s), (count.get(language(s)) || 0) + 1);
  return [...count].sort((a, b) => b[1] - a[1]);
}

/** The remembered language, else the system language when sources exist for it. */
function preferredLanguage(sources) {
  const saved = prefs.get('lang');
  if (saved != null) return saved;
  const own = navigator.language.split('-')[0];
  return sources.some((s) => language(s) === own) ? own : 'all';
}

export function languageSelect(sources) {
  return h('select', { 'aria-label': 'Language', value: preferredLanguage(sources) },
    h('option', { value: 'all', text: 'All languages' }),
    languages(sources).map(([l, n]) => h('option', { value: l, text: `${languageName(l)} (${n})` })));
}

export const inLanguage = (s, lang) => lang === 'all' || language(s) === lang || (language(s) === '' && lang !== '');
export const isAdult = (s) => s.contentType === 'HENTAI';
/** Sources the user wants to see at all. */
export async function visibleSources() {
  const [sources, off] = await Promise.all([loadSources(), invoke('switched_off_sources')]);
  return { off: new Set(off), sources: sources.filter((s) => !isOn('no_nsfw') || !isAdult(s)) };
}

/** Large general sources to begin with, most reliable first. Those that do not fit the language are left out. */
const STARTERS = ['COMICK_FUN', 'MANGAKATANA', 'WEEBCENTRAL', 'MANGAPILL', 'ATSUMOE', 'DEMONICSCANS'];
/** Position among them; MangaBall, with one source per language, comes last. -1 for all others. */
const starterRank = (s) => (s.name.startsWith('MANGABALL') ? STARTERS.length : STARTERS.indexOf(s.name));

export const sourceTabs = (active) => h('div', { class: 'tabs' },
  [['sources', 'All sources'], ['suggestions', 'Suggestions']].map(([name, label]) =>
    h('a', { href: `#/${name}`, 'aria-current': name === active ? 'page' : null, text: label })));

export async function viewSources(root) {
  const [{ sources, off }, usage] = await Promise.all([visibleSources(), invoke('source_usage')]);
  const used = new Map(usage.map((u) => [u.name, u]));
  const filter = h('input', { type: 'search', placeholder: 'Filter sources', 'aria-label': 'Filter sources' });
  const lang = languageSelect(sources);
  const adult = h('input', { type: 'checkbox', checked: prefs.get('showAdult') });
  const body = h('div');

  const item = (s) => {
    const u = used.get(s.name);
    return h('div', { class: 'source' },
      h('a', { href: `#/browse/${s.name}` },
        h('span', { class: 'name', text: s.title }),
        h('span', { class: 'muted', text: isAdult(s) ? `${languageName(s.locale)}, 18+` : languageName(s.locale) })),
      iconButton('pin', u?.pinned ? `Unpin ${s.title}` : `Pin ${s.title}`, action(async () => {
        const pinned = !u?.pinned;
        await invoke('set_source_pinned', { source: s.name, pinned });
        used.set(s.name, { usedAt: 0, ...u, pinned });
        render();
      }), { 'aria-pressed': String(!!u?.pinned) }),
      iconButton('hide', off.has(s.name) ? `Show ${s.title} again` : `Hide ${s.title}`, action(async () => {
        const enabled = off.has(s.name);
        await invoke('set_source_enabled', { source: s.name, enabled });
        if (enabled) off.delete(s.name);
        else off.add(s.name);
        render();
      })));
  };
  const section = (title, list, note) => list.length
    ? h('section', {}, h('h2', { text: title }), note ? h('p', { class: 'muted', text: note }) : null, h('div', { class: 'source-list' }, list.map(item)))
    : null;

  function render() {
    const q = filter.value.trim().toLowerCase();
    const shown = sources
      .filter((s) => !s.isBroken && (adult.checked || !isAdult(s)) && inLanguage(s, lang.value)
        && (!q || s.title.toLowerCase().includes(q) || s.name.toLowerCase().includes(q)))
      .sort((a, b) => a.title.localeCompare(b.title));
    const hidden = shown.filter((s) => off.has(s.name));
    const pinned = shown.filter((s) => !off.has(s.name) && used.get(s.name)?.pinned);
    const recent = shown.filter((s) => !off.has(s.name) && used.get(s.name)?.usedAt > 0 && !pinned.includes(s))
      .sort((a, b) => used.get(b.name).usedAt - used.get(a.name).usedAt).slice(0, 6);
    const others = shown.filter((s) => !off.has(s.name) && !pinned.includes(s) && !recent.includes(s));
    // Until the user has favourites of their own, the list begins with sources that are worth a first look.
    const fresh = !q && ![...used.values()].some((u) => u.pinned || u.usedAt > 0);
    const starters = fresh ? others.filter((s) => starterRank(s) >= 0).sort((a, b) => starterRank(a) - starterRank(b)).slice(0, 8) : [];
    const rest = others.filter((s) => !s.needsBrowser && !isAdult(s) && !starters.includes(s));
    const grown = others.filter((s) => !s.needsBrowser && isAdult(s));
    // Android cannot open a website for a check yet.
    const guarded = isAndroid ? [] : others.filter((s) => s.needsBrowser);
    body.replaceChildren(...[section('Pinned', pinned), section('Recently used', recent),
      section('Good to start with', starters, 'Large collections of all kinds. Open one to look around, or search all sources at once.'),
      section(pinned.length || recent.length || starters.length ? 'Other sources' : plural(rest.length, 'source'), rest),
      section('18+ sources', grown),
      section('Ask for a browser check', guarded, 'These websites block apps until you have opened them in a browser window. Some may refuse even then.'),
      hidden.length ? h('details', { class: 'quiet-sources' }, h('summary', { text: `${plural(hidden.length, 'hidden source')}` }), h('div', { class: 'source-list' }, hidden.map(item))) : null].filter(Boolean));
    if (!shown.length) body.append(h('p', { class: 'muted', text: 'No source matches. Try another language or clear the filter.' }));
  }
  filter.addEventListener('input', render);
  lang.addEventListener('change', () => { prefs.set('lang', lang.value); render(); });
  adult.addEventListener('change', () => { prefs.set('showAdult', adult.checked); render(); });

  root.append(
    h('header', { class: 'head' }, h('h1', { text: PLACES.sources }), h('div', { class: 'actions' },
      iconButton('shuffle', 'Open a random title', action(randomTitle)), searchForm())),
    sourceTabs('sources'),
    h('div', { class: 'toolbar' }, filter, lang, isOn('no_nsfw') ? null : h('label', { class: 'check' }, adult, h('span', { text: 'Show 18+' }))),
    body);
  render();
}

/** Port of `ExploreRepository.findRandomManga`: a title of a source in use. */
async function randomTitle() {
  const [{ sources, off }, usage] = await Promise.all([visibleSources(), invoke('source_usage')]);
  const lang = preferredLanguage(sources);
  const ok = sources.filter((s) => !off.has(s.name) && !s.needsBrowser && !s.isBroken && (!isAdult(s) || prefs.get('showAdult')) && inLanguage(s, lang));
  const inUse = ok.filter((s) => usage.some((u) => u.name === s.name && (u.pinned || u.usedAt > 0)));
  const from = inUse.length ? inUse : ok;
  toast('Looking for something…', 60000);
  for (let i = 0; i < 5 && from.length; i++) {
    const [s] = from.splice(Math.floor(Math.random() * from.length), 1);
    const { items } = await invoke('browse', { source: s.name, offset: 0, order: null, filter: {} }).catch(() => ({ items: [] }));
    const list = items.filter((m) => prefs.get('showAdult') || !isAdultTitle(m));
    if (list.length) {
      document.getElementById('toast').hidden = true;
      return openManga(list[Math.floor(Math.random() * list.length)]);
    }
  }
  toast('No source answered. Try again.');
}

// ---------- one source ----------

const RATINGS = { SAFE: 'Safe', SUGGESTIVE: 'Suggestive', ADULT: '18+' };
/** Filters with several values: key → [label, name of the offered values, text of a value]. */
const CHOICES = {
  states: ['Status', 'availableStates', sentence],
  types: ['Type', 'availableContentTypes', sentence],
  demographics: ['Audience', 'availableDemographics', sentence],
  contentRating: ['Content', 'availableContentRating', (v) => RATINGS[v]],
};
const filled = (v) => (Array.isArray(v) ? v.length > 0 : !!v);
/** How many filters are set, the search text aside. */
const countFilters = (filter) => Object.entries(filter).reduce((n, [key, v]) =>
  n + (key === 'query' || !filled(v) ? 0 : Array.isArray(v) ? v.length : 1), 0);

export async function viewBrowse(root, source, query = '') {
  await loadSources();
  const meta = await invoke('source_meta', { source });
  invoke('mark_source_used', { source }).catch(() => {});
  // `MangaListFilter` as Rust reads it; missing keys mean "any".
  let filter = {};
  if (state.browse?.source === source) ({ filter } = state.browse);
  state.browse = null;
  if (filter.author && !meta.author) filter = { query: filter.author };
  let options = null;

  const search = h('input', {
    type: 'search', value: query || filter.query || '', disabled: !meta.canSearch, 'aria-label': 'Search this source',
    placeholder: meta.canSearch ? `Search ${sourceTitle(source)}` : 'This source has no search',
  });
  const order = h('select', { 'aria-label': 'Sort', value: meta.defaultOrder },
    meta.sortOrders.map((o) => h('option', { value: o, text: sentence(o) })));
  const filterBtn = button('Filters', () => { panel.hidden = !panel.hidden; filterBtn.setAttribute('aria-expanded', String(!panel.hidden)); },
    { iconName: 'filter', 'aria-expanded': 'false' });
  const savedBox = h('span', { class: 'saved-filters' });
  const panel = h('div', { class: 'filter-panel', hidden: true });
  const account = h('span', { class: 'account', hidden: true });
  const grid = h('div', { class: 'grid' });
  const foot = h('div', { class: 'foot' });
  let items = [];
  let offset = 0; // Titles read so far, hidden ones included.
  let run = 0; // Increases with every new query, so late answers to old ones are dropped.
  let busy = false;
  let done = false;
  let blank = 0; // Pages in a row with nothing to show, because everything on them is hidden.

  async function load(reset) {
    if (!reset && (busy || done)) return;
    if (reset) {
      run += 1;
      items = [];
      offset = 0;
      blank = 0;
      done = false;
      grid.replaceChildren();
    }
    const mine = run;
    busy = true;
    // Titles arrive in the places held for them.
    const waiting = bones('card', reset ? 18 : 6);
    grid.append(...waiting);
    foot.replaceChildren(h('p', { class: 'unseen', role: 'status', text: 'Loading…' }));
    const text = search.value.trim();
    try {
      const page = await invoke('browse', { source, offset, order: order.value, filter: { ...filter, query: text || null } });
      if (mine !== run) return;
      const fresh = page.items.filter((m) => !items.some((x) => x.id === m.id));
      blank = fresh.length ? 0 : blank + 1;
      done = !page.count || (page.items.length > 0 && !fresh.length) || blank > 5;
      offset += page.count;
      items.push(...fresh);
      waiting.forEach((el) => el.remove());
      grid.append(...arrive(fresh.map(mangaCard)));
      foot.replaceChildren();
      if (done && !items.length) {
        foot.append(text || countFilters(filter) ? empty('Nothing found', 'Try fewer filters or a shorter search.')
          : empty('No titles', 'The website answered, but Rustatsu found no titles on the page. The site may have changed.',
            button('Other sources', () => (location.hash = '#/sources'))));
      } else if (!done) foot.append(button('Load more', () => load(false)));
    } catch (e) {
      if (mine !== run) return;
      waiting.forEach((el) => el.remove());
      done = true;
      foot.replaceChildren(errorBox(e, browserButton(e, () => { done = false; load(!items.length); loadFilters(); showAccount(); }),
        button('Try again', () => { done = false; load(!items.length); }),
        button('Other sources', () => (location.hash = '#/sources'))));
    } finally {
      if (mine === run) {
        busy = false;
        // Observing anew reports the current state, so a short page is followed by the next one.
        observer.unobserve(sentinel);
        if (!done) observer.observe(sentinel);
      }
    }
  }

  /** Takes over a changed filter and asks the source again. */
  function apply(change) {
    Object.assign(filter, change);
    for (const key of Object.keys(filter)) if (!filled(filter[key])) delete filter[key];
    if (search.value && !meta.canFilterSearch && countFilters(filter)) {
      search.value = '';
      toast('This source cannot combine search with filters, so the search was cleared.');
    }
    renderFilters();
    load(true);
  }

  function renderFilters() {
    const n = countFilters(filter);
    filterBtn.querySelector('span').textContent = n ? `Filters (${n})` : 'Filters';
    const group = (label, ...content) => h('div', { class: 'filter-group' }, h('h3', { text: label }), content);
    const chip = (text, active, onclick) => h('button', { class: 'chip', text, 'data-state': active || '', 'aria-pressed': String(!!active),
      title: active === 'out' ? 'Excluded' : null, onclick });
    const groups = [];

    const available = options?.availableTags || [];
    if (available.length) {
      const [tags, out] = [filter.tags || [], filter.tagsExclude || []];
      const has = (list, t) => list.some((x) => x.key === t.key);
      const without = (list, t) => list.filter((x) => x.key !== t.key);
      const chips = available.map((t) => chip(t.title, has(tags, t) ? 'in' : has(out, t) ? 'out' : '', () => {
        if (has(out, t)) apply({ tagsExclude: without(out, t) });
        else if (has(tags, t)) apply({ tags: without(tags, t), tagsExclude: meta.excludeTags ? [...out, t] : out });
        else apply({ tags: meta.multipleTags ? [...tags, t] : [t] });
      }));
      const narrow = (q) => chips.forEach((c) => { c.hidden = !!q && !c.textContent.toLowerCase().includes(q); });
      const find = h('input', { type: 'search', placeholder: 'Find a genre', 'aria-label': 'Find a genre', value: renderFilters.find || '',
        oninput: () => { renderFilters.find = find.value; narrow(find.value.trim().toLowerCase()); } });
      narrow((renderFilters.find || '').trim().toLowerCase());
      groups.push(group('Genres',
        h('p', { class: 'muted', text: meta.excludeTags ? 'Press once to include a genre, twice to exclude it.' : meta.multipleTags ? 'Pick one or more genres.' : 'This source filters by one genre at a time.' }),
        available.length > 30 ? find : null, h('div', { class: 'chips' }, chips)));
    }
    for (const [key, [label, offered, text]] of Object.entries(CHOICES)) {
      const values = (options?.[offered] || []).filter((v) => key !== 'contentRating' || v !== 'ADULT' || !isOn('no_nsfw'));
      if (!values.length) continue;
      const picked = filter[key] || [];
      groups.push(group(label, h('div', { class: 'chips' }, values.map((v) => chip(text(v), picked.includes(v) ? 'in' : '',
        () => apply({ [key]: picked.includes(v) ? picked.filter((x) => x !== v) : [...picked, v] }))))));
    }
    const locales = options?.availableLocales || [];
    const language = (label, key) => h('label', {}, h('span', { text: label }), h('select', { value: filter[key] || '', onchange: (e) => apply({ [key]: e.target.value || null }) },
      h('option', { value: '', text: 'Any' }), [...locales].sort((a, b) => languageName(a).localeCompare(languageName(b))).map((l) => h('option', { value: l, text: languageName(l) }))));
    const year = (label, key) => h('label', {}, h('span', { text: label }), h('input', { type: 'number', min: 1930, max: new Date().getFullYear() + 1, value: filter[key] || '',
      onchange: (e) => apply({ [key]: Number(e.target.value) || 0 }) }));
    const fields = [
      locales.length > 1 ? language('Translated into', 'locale') : null,
      locales.length > 1 && meta.originalLanguage ? language('Original language', 'originalLocale') : null,
      meta.year ? year('Year', 'year') : null,
      meta.yearRange ? [year('From year', 'yearFrom'), year('To year', 'yearTo')] : null,
      meta.author ? h('label', {}, h('span', { text: 'Author' }), h('input', { type: 'text', value: filter.author || '', onchange: (e) => apply({ author: e.target.value.trim() || null }) })) : null,
    ].flat().filter(Boolean);
    if (fields.length) groups.push(h('div', { class: 'filter-fields' }, fields));
    if (n) {
      groups.push(h('div', { class: 'actions' },
        button('Clear filters', () => { filter = {}; apply({}); }, { kind: 'quiet' }),
        button('Save these filters', action(async () => {
          const name = await askText('Save filters', { label: 'Name', confirm: 'Save' });
          if (!name) return;
          await invoke('save_filter', { filter: { name, source, filter } });
          await showSaved();
        }), { kind: 'quiet' })));
    }
    // Rebuilding must not throw the user back to the first genre or lose the keyboard position.
    const focus = [...panel.querySelectorAll('button, input, select')].indexOf(document.activeElement);
    const scroll = panel.querySelector('.chips')?.scrollTop;
    panel.replaceChildren(...groups);
    if (scroll) panel.querySelector('.chips').scrollTop = scroll;
    if (focus >= 0) panel.querySelectorAll('button, input, select')[focus]?.focus({ preventScroll: true });
    filterBtn.hidden = !groups.length;
  }

  async function showSaved() {
    const list = await invoke('saved_filters', { source });
    savedBox.replaceChildren(...list.map((f) => h('span', { class: 'saved-filter' },
      h('button', { class: 'chip', text: f.name, onclick: () => {
        filter = structuredClone(f.filter);
        search.value = filter.query || '';
        delete filter.query;
        apply({});
      } }),
      holdButton(iconButton('close', `Delete the filter ${f.name}`), {
        title: 'Delete saved filter?', text: `“${f.name}” will be removed.`, confirm: 'Delete',
      }, async () => {
        await invoke('delete_filter', { source, name: f.name });
        await showSaved();
      }))));
  }

  root.append(
    h('header', { class: 'head' },
      h('h1', { text: sourceTitle(source) }),
      h('form', { class: 'search', role: 'search', onsubmit: (e) => {
        e.preventDefault();
        if (search.value && !meta.canFilterSearch && countFilters(filter)) {
          filter = {};
          renderFilters();
          toast('This source cannot combine search with filters, so the filters were cleared.');
        }
        load(true);
      } }, search)),
    h('div', { class: 'toolbar' }, order, filterBtn, savedBox, h('span', { class: 'spacer' }), account),
    panel, grid, foot);

  order.addEventListener('change', () => load(true));
  const observer = new IntersectionObserver(([e]) => e.isIntersecting && offset && load(false), { root: main, rootMargin: '800px' });
  const sentinel = h('div', { class: 'sentinel' });
  root.append(sentinel);
  observer.observe(sentinel);
  elasticPull(main, root, { label: (enough) => (enough ? 'Let go to load again' : 'Pull to load again'), onpull: () => load(true) });

  // Titles first; filters appear when the source has answered.
  renderFilters();
  load(true);
  showAccount();
  showSaved().catch((e) => console.warn('saved filters', e));
  await loadFilters();

  /** Log in or log out, on sources with accounts. */
  async function showAccount() {
    const info = await invoke('source_account', { source }).catch(() => null);
    account.hidden = !info || (isAndroid && !info.loggedIn);
    if (account.hidden) return;
    if (!info.loggedIn) {
      account.replaceChildren(button('Log in', action(async () => {
        await openBrowser({ source, url: info.loginUrl, login: true, challenge: false });
        await showAccount();
        load(true);
      }), { kind: 'quiet' }));
      return;
    }
    const name = h('span', { class: 'muted', text: 'Logged in' });
    account.replaceChildren(name, button('Log out', action(async () => {
      await invoke('log_out', { source });
      await showAccount();
      load(true);
    }), { kind: 'quiet' }));
    invoke('source_username', { source }).then((user) => { name.textContent = `Logged in as ${user}`; }).catch(() => {});
  }

  async function loadFilters() {
    if (options) return;
    try {
      options = await invoke('filter_options', { source });
      renderFilters();
    } catch (e) {
      console.warn('filters', e);
    }
  }
}
