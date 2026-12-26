// Searching all sources at once.

import {
  arrive, button, empty, h, icon, invoke, isAdultTitle, isOn, languageName, mangaCard, plural, prefs, reload, rememberSearch, searchForm, shown, skeleton, sourceTitle, state,
} from './core.js';
import { beforeApostrophe, beginnings, didYouMean, rankTitle } from './match.js';
import { inLanguage, isAdult, languageSelect, visibleSources } from './sources.js';

// Kotatsu asks 4 at a time, on a phone. Every source is another website, so more at once load none of them more.
const PARALLEL = 8;
/** Time after which a search without the very title looks for a typing mistake, though some sources have not answered yet. */
const PATIENCE = 8000;
/** A website that takes longer than this counts as not answering. Some never do, and the search would never end. */
const TIME_LIMIT = 20000;
/** Sources asked for the beginning of a word, to find out how a title is spelled. */
const SPELLING_SOURCES = 6;

const byRank = (query) => (a, b) => rankTitle(query, b) - rankTitle(query, a);
const namesOf = (list) => list.flatMap((m) => [m.title, ...(m.altTitles || [])]).filter(Boolean);
const addressOf = (query) => `#/search/${encodeURIComponent(query)}`;

/** Asks one source. Returns its fitting titles, best first, and the names of all it sent. */
async function askSource(name, query) {
  const limit = new Promise((_, reject) => { setTimeout(() => reject(new Error('timed out')), TIME_LIMIT); });
  const ask = async (text) => (await Promise.race([limit, invoke('browse', { source: name, offset: 0, order: null, filter: { query: text } })])).items;
  // Some sites answer a search with unrelated popular titles.
  const fitting = (list) => list.filter((m) => rankTitle(query, m) > 0).sort(byRank(query));
  let all = await ask(query);
  const short = beforeApostrophe(query);
  if (short && !fitting(all).length) all = await ask(short);
  return { hits: fitting(all), names: namesOf(all) };
}

/** What the search page shows before anything was typed. */
function recentSearches() {
  const list = prefs.get('searches').slice(0, 12);
  if (!list.length) return empty('Find something to read', 'Type a title, or part of it. Small spelling mistakes are fine. You can also paste the address of a title from its website.');
  const section = h('section', {}, h('h2', { text: 'Recent searches' }),
    h('div', { class: 'chips' }, list.map((q) => h('a', { class: 'chip', href: addressOf(q), text: q }))),
    button('Clear', () => { prefs.set('searches', null); section.replaceWith(recentSearches()); }, { kind: 'quiet' }));
  return section;
}

export async function viewSearch(root, query = '') {
  const [visible, usage, library] = await Promise.all([visibleSources(), invoke('source_usage'), invoke('library', { categoryId: null })]);
  if (!query) state.replacing = null; // Opened from the navigation, not to replace a title.
  const { replacing } = state;
  const use = new Map(usage.map((u) => [u.name, u]));
  // Sites with a browser check would only fail here, unless the user chose one.
  const sources = visible.sources.filter((s) => !visible.off.has(s.name) && (!s.needsBrowser || use.get(s.name)?.pinned))
    // What the user reads from answers first.
    .sort((a, b) => (use.get(b.name)?.pinned || 0) - (use.get(a.name)?.pinned || 0) || (use.get(b.name)?.usedAt || 0) - (use.get(a.name)?.usedAt || 0));
  const lang = languageSelect(sources);
  const adult = h('input', { type: 'checkbox', checked: replacing?.contentRating === 'ADULT' || !!state.searchAdult });
  const summary = h('p', { class: 'muted', role: 'status' });
  const hint = h('div', { class: 'meant' });
  const results = h('div', { class: 'flow' });
  const quiet = h('details', { class: 'quiet-sources', hidden: true }, h('summary'), h('ul'));
  let run = 0;

  async function start() {
    run += 1;
    const mine = run;
    const late = () => mine !== run || !root.isConnected;
    results.replaceChildren(skeleton('card', 7, 'Searching…', 'shelf'));
    hint.replaceChildren();
    quiet.hidden = true;
    quiet.querySelector('ul').replaceChildren();
    const chosen = sources.filter((s) => !s.isBroken && s.name !== replacing?.source && (adult.checked || !isAdult(s)) && inLanguage(s, lang.value));
    const queue = [...chosen];
    const total = queue.length;
    const answered = [];
    const names = library.flatMap((x) => namesOf([x.manga]));
    let finished = 0;
    let found = 0;
    let failed = 0;
    let looking = null;

    const report = () => {
      const busy = finished < total;
      summary.textContent = busy ? `Searching ${plural(total, 'source')}, ${finished} done` : `Found in ${found} of ${plural(total, 'source')}`;
      quiet.hidden = !failed;
      quiet.querySelector('summary').textContent = `${plural(failed, 'source')} did not answer`;
    };
    const add = (s, hits) => {
      const rank = rankTitle(query, hits[0]);
      const section = h('section', { 'data-rank': rank },
        h('h2', {}, h('a', { href: `#/browse/${s.name}/${encodeURIComponent(query)}`, text: s.title }), h('small', { text: languageName(s.locale) })),
        h('div', { class: 'shelf' }, arrive(hits.slice(0, 12).map(mangaCard))));
      results.insertBefore(section, [...results.children].find((el) => Number(el.dataset.rank) < rank) || null);
    };
    /** Offers the right spelling, if sources know a title that is spelled almost like this. */
    const correct = () => {
      looking ??= (async () => {
        let meant = didYouMean(query, names);
        if (!meant && !found) {
          const more = await Promise.all(beginnings(query).flatMap((start) => answered.slice(0, SPELLING_SOURCES)
            .map((name) => askSource(name, start).then((r) => r.names, () => []))));
          meant = didYouMean(query, more.flat());
        }
        if (meant && !late()) {
          hint.replaceChildren(h('div', { class: 'note' }, icon('search'), h('p', { text: `Did you mean “${meant}”?` }),
            button(`Search for ${meant}`, () => {
              // The mistake is not worth offering again.
              prefs.set('searches', prefs.get('searches').filter((q) => q !== query));
              rememberSearch(meant);
              location.hash = addressOf(meant);
            }, { kind: 'primary' })));
        }
        return meant;
      })();
      return looking;
    };
    const worker = async () => {
      while (queue.length && !late()) {
        const s = queue.shift();
        try {
          const { hits: all, names: sent } = await askSource(s.name, query);
          if (late()) return;
          const hits = adult.checked ? all : all.filter((m) => !isAdultTitle(m));
          answered.push(s.name);
          names.push(...sent);
          if (hits.length) {
            if (!found) results.replaceChildren();
            found += 1;
            add(s, hits);
          }
        } catch (e) {
          if (late()) return;
          failed += 1;
          quiet.querySelector('ul').append(h('li', { text: s.title, title: String(e) }));
        }
        finished += 1;
        report();
      }
    };

    report();
    const patience = setTimeout(() => { if (!late()) correct(); }, PATIENCE);
    await Promise.all(Array.from({ length: PARALLEL }, worker));
    clearTimeout(patience);
    if (late()) return;
    // An early look came before all sources had answered; by now one may have the title as typed.
    if (found && looking && !didYouMean(query, names)) hint.replaceChildren();
    if (looking && !await looking) looking = null;
    if (found) return void correct();
    results.replaceChildren(h('p', { class: 'muted', text: 'Looking for a similar title…' }));
    const meant = await correct();
    if (!late()) results.replaceChildren(meant ? '' : nothing());
  }

  function nothing() {
    const wider = [
      lang.value !== 'all' ? button('Search in all languages', () => { lang.value = 'all'; start(); }) : null,
      !adult.checked && !isOn('no_nsfw') ? button('Include 18+', () => { adult.checked = true; start(); }) : null,
    ].filter(Boolean);
    return empty('No source has this title', 'Try fewer words, or the title in another spelling or language.', ...wider);
  }

  root.append(h('header', { class: 'head' }, h('h1', { text: replacing ? 'Find on another source' : 'Search' })),
    // A new address for every search, so going back leads through them.
    searchForm(query, (q) => { if (q === query) reload(); else location.hash = addressOf(q); }, { large: true }));
  if (!query) {
    root.append(recentSearches());
    root.querySelector('.search input').focus();
    return;
  }
  if (replacing) {
    const note = h('div', { class: 'note' }, icon('swap'),
      h('p', { text: `Open a result to move your place in “${replacing.title}” from ${sourceTitle(replacing.source)} to it.` }),
      button('Just search', () => { state.replacing = null; note.remove(); }, { kind: 'quiet' }));
    root.append(note);
  }
  const mine = replacing ? [] : library.filter((x) => rankTitle(query, x.manga) > 0 || rankTitle(query, shown(x.manga)) > 0);
  root.append(h('div', { class: 'toolbar' }, lang, isOn('no_nsfw') ? null : h('label', { class: 'check' }, adult, h('span', { text: 'Include 18+' })), h('span', { class: 'spacer' }), summary),
    hint, mine.length ? h('section', { class: 'mine' }, h('h2', { text: 'In your library' }), h('div', { class: 'shelf' }, mine.slice(0, 12).map(mangaCard))) : '',
    results, quiet);
  lang.addEventListener('change', () => { prefs.set('lang', lang.value); start(); });
  adult.addEventListener('change', () => { state.searchAdult = adult.checked; start(); });
  start();
}
