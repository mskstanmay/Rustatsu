// Rustatsu UI. Plain ES module, no build step. All data comes from Rust commands;
// remote text is always inserted with textContent (never innerHTML).

const { invoke, convertFileSrc } = window.__TAURI__.core;

const main = document.getElementById('main');
const readerEl = document.getElementById('reader');
const toastEl = document.getElementById('toast');

// ---------- helpers ----------

function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v == null || v === false) continue;
    if (k.startsWith('on')) el.addEventListener(k.slice(2), v);
    else if (k === 'class') el.className = v;
    else if (k === 'text') el.textContent = v;
    else el.setAttribute(k, v === true ? '' : v);
  }
  for (const c of children.flat()) {
    if (c == null || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return el;
}

/** Image URL proxied through Rust so the source's headers (Referer etc.) are sent. */
function img(source, url) {
  return url ? convertFileSrc(`${source}|${url}`, 'rimg') : '';
}

function cover(manga, cls = 'cover') {
  return h('img', { class: cls, src: img(manga.source, manga.coverUrl), alt: '', loading: 'lazy', decoding: 'async' });
}

function toast(msg, ms = 3500) {
  toastEl.textContent = msg;
  toastEl.hidden = false;
  clearTimeout(toast.t);
  toast.t = setTimeout(() => (toastEl.hidden = true), ms);
}

function errorBox(e) {
  return h('div', { class: 'error', text: String(e) });
}

/** HTML description from a website → plain text with paragraph breaks. */
function htmlToText(html) {
  if (!html) return '';
  const doc = new DOMParser().parseFromString(`<div>${html}</div>`, 'text/html');
  doc.querySelectorAll('br').forEach((b) => b.replaceWith('\n'));
  doc.querySelectorAll('p, div, li').forEach((p) => p.append('\n'));
  return (doc.body.textContent || '').replace(/\n{3,}/g, '\n\n').trim();
}

function chapterName(c) {
  if (c.title) return c.title;
  const parts = [];
  if (c.volume > 0) parts.push(`Vol ${c.volume}`);
  parts.push(c.number > 0 ? `Chapter ${c.number}` : 'Unnamed');
  return parts.join(' ');
}

function timeAgo(ms) {
  const s = (Date.now() - ms) / 1000;
  if (s < 60) return 'just now';
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  return new Date(ms).toLocaleDateString();
}

const state = { sources: null, mangaCache: new Map() };

async function getSources() {
  if (!state.sources) state.sources = await invoke('sources');
  return state.sources;
}

// ---------- routing ----------

const routes = {
  library: viewLibrary,
  history: viewHistory,
  sources: viewSources,
  browse: viewBrowse,
  manga: viewManga,
  settings: viewSettings,
};

async function route() {
  invoke('frontend_log', { level: 'info', message: `route ${location.hash}` }).catch(() => {});
  const [name, ...args] = location.hash.replace(/^#\/?/, '').split('/');
  const view = routes[name] || viewLibrary;
  document.querySelectorAll('#sidebar a').forEach((a) =>
    a.classList.toggle('active', a.dataset.nav === (name === 'browse' ? 'sources' : name || 'library')));
  main.replaceChildren();
  main.scrollTop = 0;
  try {
    await view(...args.map(decodeURIComponent));
  } catch (e) {
    main.append(errorBox(e));
  }
}

window.addEventListener('hashchange', route);

function openManga(manga) {
  state.mangaCache.set(String(manga.id), manga);
  location.hash = `#/manga/${manga.id}`;
}

function mangaGrid(list) {
  return h('div', { class: 'grid' }, list.map((m) =>
    h('div', { class: 'card', tabindex: 0, onclick: () => openManga(m), onkeydown: (e) => e.key === 'Enter' && openManga(m) },
      cover(m),
      h('div', { class: 'title', text: m.title || m.url }))));
}

// ---------- views ----------

async function viewLibrary(categoryId) {
  const categories = await invoke('categories');
  const current = categories.find((c) => String(c.id) === categoryId) || categories[0];
  const tabs = h('div', { class: 'toolbar' },
    categories.map((c) => h('button', {
      class: c.id === current.id ? 'primary' : '',
      onclick: () => (location.hash = `#/library/${c.id}`),
      text: c.title,
    })),
    h('button', {
      text: '+ Category',
      onclick: async () => {
        const title = prompt('Category name');
        if (!title) return;
        const c = await invoke('create_category', { title }).catch((e) => toast(e));
        if (c) location.hash = `#/library/${c.id}`;
      },
    }));
  const list = await invoke('favourites', { categoryId: current.id });
  main.append(h('h1', { text: 'Library' }), tabs,
    list.length ? mangaGrid(list) : h('div', { class: 'empty', text: 'Nothing here yet. Add titles from Sources, or import a Kotatsu backup in Settings.' }));
}

async function viewHistory() {
  const items = await invoke('history', { limit: 300 });
  main.append(h('h1', { text: 'History' }));
  if (!items.length) {
    main.append(h('div', { class: 'empty', text: 'No reading history yet.' }));
    return;
  }
  main.append(h('div', { class: 'list' }, items.map(({ entry, manga }) => {
    const pct = entry.percent >= 0 ? Math.round(entry.percent * 100) : null;
    const row = h('div', { class: 'row', onclick: () => openManga(manga) },
      cover(manga, 'thumb'),
      h('div', { class: 'grow' },
        h('div', { class: 'name', text: manga.title }),
        h('div', { class: 'muted', text: `${sourceTitle(manga.source)} · ${timeAgo(entry.updatedAt)}${pct != null ? ` · ${pct}%` : ''}` }),
        pct != null ? h('div', { class: 'progress' }, h('div', { style: `width:${pct}%` })) : null),
      h('button', {
        text: 'Remove',
        onclick: async (e) => {
          e.stopPropagation();
          await invoke('remove_history', { mangaId: manga.id });
          row.remove();
        },
      }));
    return row;
  })));
}

function sourceTitle(name) {
  return state.sources?.find((s) => s.name === name)?.title || name;
}

async function viewSources() {
  const sources = await getSources();
  const locales = [...new Set(sources.map((s) => s.locale || 'multi'))].sort();
  const saved = JSON.parse(localStorage.getItem('sourcesFilter') || '{}');
  const search = h('input', { type: 'search', placeholder: 'Filter sources…', value: saved.q || '' });
  const lang = h('select', {}, h('option', { value: '', text: 'All languages' }),
    locales.map((l) => h('option', { value: l, text: l, selected: saved.lang === l })));
  const broken = h('input', { type: 'checkbox', checked: !!saved.broken });
  const count = h('span', { class: 'muted' });
  const list = h('div', { class: 'list' });

  function render() {
    const q = search.value.trim().toLowerCase();
    localStorage.setItem('sourcesFilter', JSON.stringify({ q, lang: lang.value, broken: broken.checked }));
    const shown = sources.filter((s) =>
      (broken.checked || !s.isBroken) &&
      (!lang.value || (s.locale || 'multi') === lang.value) &&
      (!q || s.title.toLowerCase().includes(q) || s.name.toLowerCase().includes(q)));
    count.textContent = `${shown.length} of ${sources.length}`;
    list.replaceChildren(...shown.slice(0, 400).map((s) =>
      h('div', { class: 'row', onclick: () => (location.hash = `#/browse/${s.name}`) },
        h('div', { class: 'grow' }, h('div', { class: 'name', text: s.title }), h('div', { class: 'muted', text: s.name })),
        s.contentType === 'HENTAI' ? h('span', { class: 'badge warn', text: '18+' }) : null,
        s.isBroken ? h('span', { class: 'badge warn', text: 'broken' }) : null,
        h('span', { class: 'badge', text: s.locale || 'multi' }))));
  }
  search.addEventListener('input', render);
  lang.addEventListener('change', render);
  broken.addEventListener('change', render);
  main.append(h('h1', { text: 'Sources' }),
    h('div', { class: 'toolbar' }, search, lang, h('label', {}, broken, ' Show broken'), h('span', { class: 'spacer' }), count),
    list);
  render();
}

async function viewBrowse(source, query = '') {
  const sources = await getSources();
  const info = sources.find((s) => s.name === source);
  const meta = await invoke('source_meta', { source });
  const search = h('input', { type: 'search', placeholder: meta.canSearch ? 'Search…' : 'Search not supported', value: query, disabled: !meta.canSearch });
  const order = h('select', { disabled: !!query }, meta.sortOrders.map((o) =>
    h('option', { value: o, text: o.toLowerCase().replace(/_/g, ' '), selected: o === meta.defaultOrder })));
  const grid = h('div', { class: 'grid' });
  const status = h('div', { class: 'empty', text: 'Loading…' });
  const more = h('button', { text: 'Load more', hidden: true });
  let items = [];
  let loading = false;
  let done = false;

  async function load(reset) {
    if (loading || (done && !reset)) return;
    loading = true;
    if (reset) {
      items = [];
      done = false;
      grid.replaceChildren();
    }
    status.textContent = 'Loading…';
    status.hidden = false;
    more.hidden = true;
    try {
      const page = await invoke('browse', {
        source, offset: items.length, query: search.value || null, order: search.value ? null : order.value,
      });
      if (!page.length) done = true;
      const fresh = page.filter((m) => !items.some((x) => x.id === m.id));
      if (!fresh.length) done = true;
      items.push(...fresh);
      grid.append(...mangaGrid(fresh).children);
      status.hidden = items.length > 0;
      status.textContent = items.length ? '' : 'Nothing found.';
      more.hidden = done;
    } catch (e) {
      status.hidden = false;
      status.replaceChildren(errorBox(e));
    } finally {
      loading = false;
    }
  }

  search.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      order.disabled = !!search.value;
      load(true);
    }
  });
  order.addEventListener('change', () => load(true));
  more.addEventListener('click', () => load(false));
  const sentinel = h('div', { style: 'height:1px' });
  new IntersectionObserver((e) => e[0].isIntersecting && items.length && load(false), { root: main, rootMargin: '600px' })
    .observe(sentinel);

  main.append(h('h1', { text: info?.title || source }),
    h('div', { class: 'toolbar' }, search, order, h('span', { class: 'spacer' }), h('span', { class: 'badge', text: info?.locale || 'multi' })),
    grid, status, more, sentinel);
  load(true);
}

async function viewManga(id) {
  let manga = state.mangaCache.get(id) || (await invoke('cached_manga', { id: Number(id) }));
  if (!manga) throw new Error('This title is no longer cached. Open it again from its source.');
  const loading = h('div', { class: 'empty', text: 'Loading details…' });
  main.append(renderMangaHeader(manga, null, []), loading);
  let details;
  try {
    details = await invoke('details', { manga });
  } catch (e) {
    loading.replaceWith(errorBox(e));
    return;
  }
  manga = details.manga;
  state.mangaCache.set(String(manga.id), manga);
  main.replaceChildren(renderMangaHeader(manga, details.history, details.categories), renderChapters(manga, details.history));
}

function renderMangaHeader(manga, history, inCategories) {
  const chapters = manga.chapters || [];
  const currentIndex = history ? chapters.findIndex((c) => c.id === history.chapterId) : -1;
  const readBtn = h('button', {
    class: 'primary',
    disabled: !chapters.length,
    text: currentIndex >= 0 ? `Continue · ${chapterName(chapters[currentIndex])}` : 'Start reading',
    onclick: () => openReader(manga, Math.max(currentIndex, 0), currentIndex >= 0 ? history.page : 0),
  });
  const favBtn = h('button', {
    text: inCategories.length ? '★ In library' : '☆ Add to library',
    onclick: async () => {
      const cats = await invoke('categories');
      const target = cats[0];
      const add = !inCategories.length;
      await invoke('set_favourite', { manga, categoryId: target.id, favourite: add });
      inCategories = add ? [target.id] : [];
      favBtn.textContent = add ? '★ In library' : '☆ Add to library';
      toast(add ? `Added to “${target.title}”` : 'Removed from library');
    },
  });
  const tags = [...(manga.tags || [])].map((t) => h('span', { class: 'badge', text: t.title }));
  return h('div', { class: 'details' },
    cover(manga),
    h('div', {},
      h('h1', { text: manga.title }),
      manga.altTitles?.length ? h('div', { class: 'muted', text: manga.altTitles.join(' · ') }) : null,
      h('div', { class: 'meta' },
        h('span', { class: 'badge', text: sourceTitle(manga.source) }),
        manga.state ? h('span', { class: 'badge', text: manga.state.toLowerCase() }) : null,
        manga.authors?.length ? h('span', { class: 'badge', text: manga.authors.join(', ') }) : null,
        manga.contentRating === 'ADULT' ? h('span', { class: 'badge warn', text: '18+' }) : null),
      h('div', { class: 'toolbar' }, readBtn, favBtn,
        h('a', { href: manga.publicUrl, target: '_blank', class: 'muted', text: 'Open website' })),
      tags.length ? h('div', { class: 'meta' }, tags) : null,
      h('p', { class: 'description', text: htmlToText(manga.description) })));
}

function renderChapters(manga, history) {
  const chapters = manga.chapters || [];
  const currentIndex = history ? chapters.findIndex((c) => c.id === history.chapterId) : -1;
  let newestFirst = true;
  const list = h('div', { class: 'list chapters' });
  function render() {
    const order = chapters.map((c, i) => [c, i]);
    if (newestFirst) order.reverse();
    list.replaceChildren(...order.map(([c, i]) => h('div', {
      class: `row${i < currentIndex ? ' read' : ''}${i === currentIndex ? ' current' : ''}`,
      onclick: () => openReader(manga, i, i === currentIndex ? history.page : 0),
    },
    h('div', { class: 'grow' },
      h('div', { class: 'name', text: chapterName(c) }),
      h('div', { class: 'muted', text: [c.branch, c.scanlator, c.uploadDate > 0 ? new Date(c.uploadDate).toLocaleDateString() : null].filter(Boolean).join(' · ') })))));
  }
  const sortBtn = h('button', { text: 'Newest first', onclick: () => { newestFirst = !newestFirst; sortBtn.textContent = newestFirst ? 'Newest first' : 'Oldest first'; render(); } });
  render();
  return h('div', {}, h('div', { class: 'toolbar' }, h('h2', { text: `${chapters.length} chapters` }), h('span', { class: 'spacer' }), sortBtn), list);
}

async function viewSettings() {
  const file = h('input', { type: 'file', accept: '.zip,.bk.zip,application/zip' });
  const result = h('div');
  file.addEventListener('change', async () => {
    const f = file.files[0];
    if (!f) return;
    result.replaceChildren(h('div', { class: 'muted', text: `Importing ${f.name}…` }));
    try {
      const data = Array.from(new Uint8Array(await f.arrayBuffer()));
      const r = await invoke('import_backup', { data });
      result.replaceChildren(h('div', {},
        h('p', { text: `Imported ${r.favourites} favourites, ${r.history} history entries, ${r.categories} categories, ${r.bookmarks} bookmarked titles and ${r.sources} source settings.` }),
        r.skippedSections.length ? h('p', { class: 'muted', text: `Not imported yet: ${r.skippedSections.join(', ')}` }) : null,
        r.errors.length ? errorBox(`${r.errors.length} records failed:\n${r.errors.slice(0, 10).join('\n')}`) : null));
    } catch (e) {
      result.replaceChildren(errorBox(e));
    }
  });
  main.append(h('h1', { text: 'Settings' }),
    h('h2', { text: 'Import from Kotatsu' }),
    h('p', { class: 'muted', text: 'Choose a Kotatsu backup (.bk.zip). Favourites, categories, history, bookmarks and enabled sources are imported; ids are compatible, so titles match the same sources here.' }),
    file, result,
    h('h2', { text: 'About' }),
    h('p', { class: 'muted', text: 'Rustatsu — a Rust port of Kotatsu (GPL-3.0). Early preview.' }));
}

// ---------- reader ----------

async function openReader(manga, chapterIndex, startPage = 0) {
  const chapters = manga.chapters || [];
  if (!chapters.length) return;
  const mode = localStorage.getItem('readerMode') || 'webtoon';
  const r = { manga, chapters, index: chapterIndex, page: startPage, pages: [], mode };

  const title = h('div', { class: 'title' });
  const counter = h('span', { class: 'muted' });
  const modeSel = h('select', {}, [['webtoon', 'Webtoon'], ['ltr', 'Paged (LTR)'], ['rtl', 'Paged (RTL)']]
    .map(([v, t]) => h('option', { value: v, text: t, selected: v === mode })));
  const prevBtn = h('button', { text: '‹ Prev', onclick: () => goChapter(-1) });
  const nextBtn = h('button', { text: 'Next ›', onclick: () => goChapter(1) });
  const body = h('div', { class: 'rbody' });
  const bar = h('div', { class: 'rbar' }, h('button', { text: '✕', title: 'Close (Esc)', onclick: close }), title, counter, prevBtn, nextBtn, modeSel);
  readerEl.replaceChildren(bar, body);
  readerEl.hidden = false;

  modeSel.addEventListener('change', () => {
    r.mode = modeSel.value;
    localStorage.setItem('readerMode', r.mode);
    render();
  });

  let saveTimer;
  function saveProgress() {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      const within = r.pages.length ? (r.page + 1) / r.pages.length : 0;
      const percent = (r.index + within) / r.chapters.length;
      invoke('save_progress', { manga: r.manga, chapterId: r.chapters[r.index].id, page: r.page, percent })
        .catch((e) => console.warn('progress', e));
    }, 400);
  }

  function updateBar() {
    title.textContent = `${r.manga.title} — ${chapterName(r.chapters[r.index])}`;
    counter.textContent = r.pages.length ? `${r.page + 1} / ${r.pages.length}` : '';
    prevBtn.disabled = r.index <= 0;
    nextBtn.disabled = r.index >= r.chapters.length - 1;
  }

  async function loadChapter(index, page) {
    r.index = index;
    r.page = page;
    r.pages = [];
    updateBar();
    body.className = 'rbody';
    body.replaceChildren(h('div', { class: 'status', text: 'Loading pages…' }));
    try {
      r.pages = await invoke('pages', { chapter: r.chapters[index] });
    } catch (e) {
      body.replaceChildren(h('div', { class: 'status' }, errorBox(e)));
      return;
    }
    if (!r.pages.length) {
      body.replaceChildren(h('div', { class: 'status', text: 'This chapter has no pages.' }));
      return;
    }
    r.page = Math.min(r.page, r.pages.length - 1);
    render();
    saveProgress();
  }

  function pageImg(i) {
    const el = h('img', { src: img(r.manga.source, r.pages[i]), alt: `Page ${i + 1}`, decoding: 'async', 'data-index': i });
    el.addEventListener('error', () => el.classList.add('failed'));
    return el;
  }

  function render() {
    updateBar();
    if (r.mode === 'webtoon') {
      body.className = 'rbody webtoon';
      const imgs = r.pages.map((_, i) => {
        const el = pageImg(i);
        el.loading = Math.abs(i - r.page) < 4 ? 'eager' : 'lazy';
        return el;
      });
      body.replaceChildren(...imgs, h('div', { class: 'status' },
        r.index < r.chapters.length - 1 ? h('button', { class: 'primary', text: 'Next chapter', onclick: () => goChapter(1) }) : 'Last chapter'));
      const observer = new IntersectionObserver((entries) => {
        for (const e of entries) {
          if (e.isIntersecting) {
            r.page = Number(e.target.dataset.index);
            updateBar();
            saveProgress();
          }
        }
      }, { root: body, threshold: 0.5 });
      imgs.forEach((el) => observer.observe(el));
      requestAnimationFrame(() => imgs[r.page]?.scrollIntoView());
    } else {
      body.className = 'rbody paged';
      body.replaceChildren(pageImg(r.page));
      // Prefetch the next few pages.
      for (let i = r.page + 1; i < Math.min(r.page + 4, r.pages.length); i++) new Image().src = img(r.manga.source, r.pages[i]);
      body.onclick = (e) => {
        const left = e.clientX < body.clientWidth / 2;
        turn(left === (r.mode === 'rtl') ? 1 : -1);
      };
    }
  }

  function turn(delta) {
    const next = r.page + delta;
    if (next < 0) return goChapter(-1, true);
    if (next >= r.pages.length) return goChapter(1);
    r.page = next;
    render();
    saveProgress();
  }

  function goChapter(delta, toEnd = false) {
    const i = r.index + delta;
    if (i < 0 || i >= r.chapters.length) {
      toast(delta > 0 ? 'This is the last chapter' : 'This is the first chapter');
      return;
    }
    loadChapter(i, toEnd ? Number.MAX_SAFE_INTEGER : 0);
  }

  function onKey(e) {
    if (e.key === 'Escape') return close();
    if (r.mode === 'webtoon') return;
    const fwd = r.mode === 'rtl' ? 'ArrowLeft' : 'ArrowRight';
    const back = r.mode === 'rtl' ? 'ArrowRight' : 'ArrowLeft';
    if (e.key === fwd || e.key === ' ' || e.key === 'PageDown') turn(1);
    else if (e.key === back || e.key === 'PageUp') turn(-1);
  }
  document.addEventListener('keydown', onKey);

  function close() {
    document.removeEventListener('keydown', onKey);
    clearTimeout(saveTimer);
    readerEl.hidden = true;
    readerEl.replaceChildren();
    if (location.hash.startsWith('#/manga/')) route(); // refresh "continue" state
  }

  loadChapter(chapterIndex, startPage);
}

// ---------- start ----------

// Forward UI errors to the Rust log (visible in the terminal running the app).
const logToRust = (level, message) => invoke('frontend_log', { level, message: String(message) }).catch(() => {});
window.addEventListener('error', (e) => logToRust('error', `${e.message} (${e.filename}:${e.lineno})`));
window.addEventListener('unhandledrejection', (e) => logToRust('error', `unhandled: ${e.reason}`));

getSources().catch(() => {});
invoke('start_route').then((start) => {
  if (start) location.hash = start;
  else if (!location.hash) location.hash = '#/library';
  else route();
});
