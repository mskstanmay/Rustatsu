// Title page: description, library state, chapters.

import {
  DEVICE, LOCAL, action, arrive, askConfirm, bones, browserButton, button, chapterName, cover, dialog, downloadedChapters, empty, errorBox, formatDate, h,
  htmlToText, icon, iconButton, invoke, loadSources, localTitle, mangaCard, menuButton, placeToContinue, plural, preferredBranch, prefs, sentence, shown,
  skeleton, sourceInfo, sourceTitle, state, toast,
} from './core.js';
import { chooseCategories, findElsewhere, markCompleted, removeHistory } from './library.js';
import { heart, pour } from './motion.js';
import { openReader } from './reader.js';
import { trackingSection } from './tracking.js';

export async function viewManga(root, id) {
  const waiting = h('div', { class: 'title-bones details', 'aria-hidden': 'true' }, bones('card', 1)[0].querySelector('.bone-cover'), h('div', {}, ...bones('card', 1)[0].querySelector('.card-text').children));
  root.append(waiting);
  await loadSources();
  const cached = await invoke('cached_manga', { id });
  const manga = state.manga.get(id) || cached?.manga || await localTitle(id);
  if (!manga) {
    waiting.remove();
    root.append(empty('This title is not stored here', 'Open it again from its source.', button('Browse sources', () => (location.hash = '#/sources'), { kind: 'primary' })));
    return;
  }
  const model = {
    manga, history: cached?.history, categories: cached?.categories || [], local: await downloadedChapters(id),
    perPage: await invoke('time_per_page', { mangaId: id }).catch(() => 0),
  };
  if (!manga.chapters?.length) model.manga = { ...manga, chapters: cached?.manga.chapters };
  invoke('mark_updates_read', { mangaId: id }).then(() => window.dispatchEvent(new Event('badge'))).catch(() => {});

  const notice = h('div');
  const head = h('div');
  const body = h('div');
  const tracking = trackingSection(manga);
  const more = prefs.get('related') && manga.source !== LOCAL && sourceInfo(manga.source) ? relatedSection(manga) : '';
  waiting.remove();
  root.append(notice, head, tracking, body, more);
  model.reload = async () => {
    model.local = await downloadedChapters(id);
    const fresh = await invoke('cached_manga', { id });
    if (fresh) Object.assign(model, { history: fresh.history, categories: fresh.categories });
    render();
  };
  const render = () => {
    head.replaceChildren(header(model, render));
    const waited = body.querySelector('.skeleton');
    const list = model.manga.chapters?.length ? chapterList(model) : skeleton('row', 8, 'Loading chapters…');
    if (waited) arrive([list]);
    body.replaceChildren(list);
  };
  render();
  if (state.replacing && state.replacing.id !== id) notice.append(replaceNote(model));

  // Coming back from the reader: only the reading position changed.
  root.addEventListener('refresh', async () => {
    await model.reload();
    // Progress is reported in the background right after reading.
    setTimeout(tracking.refresh, 2500);
  });

  if (!sourceInfo(manga.source)) {
    showOffline(new Error('unknown source'));
    return;
  }
  await refresh();

  async function refresh() {
    try {
      const details = await invoke('details', { manga });
      // Only the title: the library state known here may have changed while the source was answering.
      model.manga = details.manga;
      state.manga.set(id, details.manga);
      notice.querySelector('.error')?.remove();
      render();
      if (!details.manga.chapters?.length) body.replaceChildren(empty('No chapters listed', 'The source shows this title without any chapters.', elsewhere()));
    } catch (e) {
      showOffline(e);
    }
  }

  function elsewhere() {
    return button('Find on other sources', () => findElsewhere(model.manga), { iconName: 'swap' });
  }
  function showOffline(e) {
    // Without a stored chapter list, downloaded chapters are still readable.
    if (!model.manga.chapters?.length && model.local.size) model.manga = { ...model.manga, chapters: [...model.local.values()] };
    render();
    notice.querySelector('.error')?.remove();
    notice.append(errorBox(e, browserButton(e, refresh), elsewhere()));
    if (!model.manga.chapters?.length) body.replaceChildren();
  }
}

/** Similar titles of the same source, asked for only when the user opens the section. */
function relatedSection(manga) {
  const body = h('div', { class: 'shelf-wrap' });
  const el = h('details', { class: 'related' }, h('summary', {}, h('h2', { text: 'More like this' })), body);
  const load = async () => {
    body.replaceChildren(skeleton('card', 8, `Asking ${sourceTitle(manga.source)}…`, 'shelf'));
    try {
      const list = await invoke('related', { manga });
      body.replaceChildren(list.length
        ? h('div', { class: 'shelf' }, arrive(list.slice(0, 30).map(mangaCard)))
        : h('p', { class: 'muted', text: 'The source has no similar titles.' }));
    } catch (e) {
      body.replaceChildren(errorBox(e, browserButton(e, load), button('Try again', load)));
    }
  };
  el.addEventListener('toggle', () => { if (el.open && !body.children.length) load(); });
  return el;
}

/** Port of `ReadingTimeUseCase`: `20` pages per chapter, 10 seconds per page until known. */
function readingTime(model, chapters) {
  if (!prefs.get('readingTime') || !chapters.length) return null;
  const perPage = model.perPage > 0 ? model.perPage / 1000 : 10;
  const left = Math.max(0, 1 - Math.max(model.history?.percent || 0, 0));
  const minutes = Math.round((chapters.length * 20 * perPage * left) / 60);
  if (minutes < 1) return null;
  const hours = Math.floor(minutes / 60);
  const text = hours ? `${hours} h ${minutes % 60 ? `${minutes % 60} min` : ''}`.trim() : `${minutes} min`;
  return [model.history ? 'Left to read' : 'Reading time', `about ${text}`];
}

/** Lets the user give a title another name, cover and rating. Port of `OverrideConfigActivity`. */
async function editTitle(manga) {
  const own = await invoke('manga_prefs', { mangaId: manga.id });
  const next = await dialog('Edit title', (close) => {
    const name = h('input', { type: 'text', value: own.title || '', placeholder: manga.title });
    const image = h('input', { type: 'text', value: own.coverUrl || '', placeholder: 'https://…' });
    const rating = h('select', { value: own.contentRating || '' },
      [['', `As on the website${manga.contentRating ? ` (${sentence(manga.contentRating)})` : ''}`], ['SAFE', 'Safe'], ['SUGGESTIVE', 'Suggestive'], ['ADULT', '18+']]
        .map(([v, t]) => h('option', { value: v, text: t })));
    const row = (label, control) => h('label', { class: 'stack' }, h('span', { text: label }), control);
    return h('form', { class: 'stack', onsubmit: (e) => {
      e.preventDefault();
      close({ title: name.value.trim() || null, coverUrl: image.value.trim() || null, contentRating: rating.value || null });
    } },
    row('Name', name), row('Address of a cover image', image), row('Content', rating),
    h('p', { class: 'muted', text: 'Only changes how the title looks in Rustatsu. Empty fields show what the website says.' }),
    h('div', { class: 'actions end' },
      button('Reset', () => close({ title: null, coverUrl: null, contentRating: null }), { type: 'button' }),
      button('Save', null, { kind: 'primary' })));
  });
  if (!next) return;
  await invoke('set_manga_prefs', { manga, prefs: { ...own, ...next } });
  state.overrides = await invoke('title_overrides');
}

/** Opens the source's list with a filter, e.g. for a genre. */
function browseWith(source, filter) {
  state.browse = { source, filter };
  location.hash = `#/browse/${source}`;
}

/** Asks whether the opened title takes over from the one the user came from. */
function replaceNote({ manga }) {
  const old = state.replacing;
  const note = h('div', { class: 'note' }, icon('swap'),
    h('p', { text: `Continue “${old.title}” here? Your library entry and reading position move from ${sourceTitle(old.source)} to ${sourceTitle(manga.source)}.` }),
    button('Move it here', action(async () => {
      await invoke('migrate_manga', { from: old.id, to: manga });
      state.replacing = null;
      toast(`Moved to ${sourceTitle(manga.source)}`);
      note.closest('.view').dispatchEvent(new Event('refresh'));
      note.remove();
    }), { kind: 'primary' }),
    button('No', () => { state.replacing = null; note.remove(); }, { kind: 'quiet' }));
  return note;
}

/** Chapters of the branch being read, with downloaded copies in place. */
function branchChapters(model) {
  const all = model.manga.chapters || [];
  if (model.branch === undefined || !all.some((c) => c.branch === model.branch)) {
    model.branch = preferredBranch(all, model.history?.chapterId);
  }
  return all.filter((c) => c.branch === model.branch).map((c) => model.local.get(c.id) || c);
}

function header(model, render) {
  const { history } = model;
  const { manga: original } = model;
  const manga = shown(original);
  const chapters = branchChapters(model);
  const place = placeToContinue(chapters, history);
  const start = (options) => openReader(original, chapters, place?.index ?? 0, { page: place?.page, scroll: place?.scroll, ...options });
  const read = button(place ? `Continue ${chapterName(chapters[place.index])}` : 'Start reading',
    () => start({}),
    { kind: 'primary', disabled: !chapters.length });
  const inLibrary = model.categories.length > 0;
  const favourite = h('button', { 'aria-pressed': String(inLibrary), onclick: action(async () => {
    model.categories = await chooseCategories(original, model.categories, (ids) => { model.categories = ids; render(); });
    render();
  }) }, heart(), h('span', { text: inLibrary ? 'In library' : 'Add to library' }));
  // The header is drawn anew after every change, so the change is shown in the new heart.
  if (model.inLibrary !== undefined && model.inLibrary !== inLibrary) requestAnimationFrame(() => pour(favourite.querySelector('.heart'), inLibrary));
  model.inLibrary = inLibrary;

  const online = manga.source !== LOCAL && !!sourceInfo(manga.source);
  const facts = [
    manga.authors?.length ? ['By', online ? manga.authors.map((a) => h('button', { class: 'link', text: a, title: `More by ${a}`, onclick: () => browseWith(manga.source, { author: a }) })) : manga.authors.join(', ')] : null,
    manga.state ? ['Status', sentence(manga.state)] : null,
    ['Source', online ? [h('a', { class: 'link', href: `#/browse/${manga.source}`, title: `Open ${sourceTitle(manga.source)}`, text: sourceTitle(manga.source) })] : sourceTitle(manga.source)],
    manga.rating > 0 ? ['Rating', `${(manga.rating * 10).toFixed(1)} of 10`] : null,
    manga.contentRating === 'ADULT' ? ['Content', '18+'] : null,
    readingTime(model, chapters),
  ].filter(Boolean);
  const text = htmlToText(manga.description);
  const description = h('p', { class: 'description', text });
  const expand = text.length > 420
    ? button('Show all', () => { expand.remove(); description.classList.add('open'); }, { kind: 'quiet' })
    : (description.classList.add('open'), null);

  return h('div', { class: 'details' },
    cover(original, { large: true }),
    h('div', { class: 'details-text' },
      h('h1', { text: manga.title }),
      manga.altTitles?.length ? h('p', { class: 'muted alt', text: manga.altTitles.join(', ') }) : null,
      h('dl', { class: 'facts' }, facts.map(([k, v]) => h('div', {}, h('dt', { text: k }), Array.isArray(v) ? h('dd', { class: 'links' }, v) : h('dd', { text: v })))),
      h('div', { class: 'actions' }, read, favourite,
        manga.source === LOCAL ? null : button('Other sources', () => findElsewhere(original), { iconName: 'swap', title: 'Look for this title on other websites' }),
        manga.publicUrl ? iconButton('external', 'Open website', action(() => invoke('open_external', { url: manga.publicUrl }))) : null,
        titleMenu(model, start, render)),
      text ? description : null, expand,
      manga.tags?.length ? h('ul', { class: 'tags' }, manga.tags.map((t) => h('li', {}, online ? h('button', { class: 'link', text: t.title, onclick: () => browseWith(manga.source, { tags: [t] }) }) : t.title))) : null));
}

function titleMenu(model, start, render) {
  const { manga } = model;
  const downloaded = [...model.local.values()];
  return menuButton(iconButton('more', 'More'), () => [
    ['Read without history', () => start({ incognito: true })],
    ['Edit name, cover and rating', async () => { await editTitle(manga); render(); }],
    ...(manga.chapters?.length ? [['Mark as read', async () => { await markCompleted(manga); await model.reload(); }]] : []),
    ...(model.history ? [['Remove from history', async () => {
      await removeHistory(manga, () => model.reload());
      await model.reload();
    }]] : []),
    ...(manga.publicUrl ? [['Copy the web address', async () => { await navigator.clipboard.writeText(manga.publicUrl); toast('Address copied'); }]] : []),
    ...(downloaded.length && model.history ? [['Delete chapters I have read', async () => {
      if (!await askConfirm('Delete read chapters?', 'Downloaded chapters before the one you are reading will be removed from ' + DEVICE + '.', 'Delete chapters')) return;
      const count = await invoke('delete_read_chapters', { mangaId: manga.id });
      toast(count ? `${plural(count, 'chapter')} deleted` : 'There was nothing to delete');
      await model.reload();
    }]] : []),
    ...(downloaded.length ? [['Delete all downloads', () => deleteLocal(manga, model.reload)]] : []),
  ]);
}

/** Removes a title's files after asking, unless the user is `sure`. */
export async function deleteLocal(manga, done, sure = false) {
  const local = await localTitle(manga.id);
  if (!local) return;
  if (!local.removable) return toast('This title is in one of your own folders. Rustatsu does not delete files there.', 6000);
  if (!sure && !await askConfirm(`Delete from ${DEVICE}?`, `${plural(local.chapters.length, 'chapter')} of ${shown(manga).title} will be deleted.`, 'Delete')) return;
  await invoke('delete_local_title', { id: manga.id });
  toast('Deleted');
  await done?.();
}

function chapterList(model) {
  const { manga, history } = model;
  const chapters = branchChapters(model);
  const current = history ? chapters.findIndex((c) => c.id === history.chapterId) : -1;
  const list = h('ol', { class: 'chapters' });

  const download = async (picked) => {
    if (!picked.length) return toast('Those chapters are already downloaded.');
    await invoke('download_chapters', { manga, chapters: picked });
    toast(`${plural(picked.length, 'chapter')} added to Downloads`);
    follow();
  };
  // The button of a chapter that downloads turns into a ring that fills, and then into the check mark.
  const rings = new Map(); // chapter id → button
  const ringOf = (c) => {
    if (!rings.has(c.id)) rings.set(c.id, iconButton('downloads', `Download ${chapterName(c)}`, action(() => download([c]))));
    return rings.get(c.id);
  };
  let timer = null;
  let running = new Set();
  async function follow() {
    clearTimeout(timer);
    const jobs = (await invoke('download_jobs')).filter((j) => j.mangaId === manga.id);
    const active = jobs.filter((j) => ['queued', 'downloading'].includes(j.status));
    for (const job of active) {
      const ring = rings.get(job.chapterId);
      ring?.classList.add('ring');
      ring?.classList.toggle('waits', job.status === 'queued' || !job.total);
      ring?.style.setProperty('--part', job.total ? job.completed / job.total : 0);
    }
    const now = new Set(active.map((j) => j.chapterId));
    const ended = [...running].filter((id) => !now.has(id));
    running = now;
    if (ended.length) {
      model.local = await downloadedChapters(manga.id);
      for (const id of ended) {
        const ring = rings.get(id);
        ring?.classList.remove('ring', 'waits');
        const copy = model.local.get(id);
        if (!copy) continue; // Failed or cancelled; the Downloads page says why.
        const at = chapters.findIndex((c) => c.id === id);
        if (at >= 0) chapters[at] = copy;
        ring?.replaceWith(h('span', { class: 'saved fresh', title: 'Downloaded' }, icon('check')));
      }
    }
    // Ends when nothing is left to do, or when the page is gone.
    if (now.size && wrap.isConnected) timer = setTimeout(() => follow().catch(() => {}), 600);
  }
  const missing = (from, count) => chapters.slice(from).filter((c) => c.source !== LOCAL).slice(0, count);

  const render = () => {
    const order = chapters.map((c, i) => [c, i]);
    if (model.newestFirst !== false) order.reverse();
    list.replaceChildren(...order.map(([c, i]) => {
      const local = c.source === LOCAL;
      const cls = i === current ? 'current' : i < current ? 'read' : '';
      return h('li', { class: cls },
        h('button', { class: 'chapter', onclick: () => openReader(manga, chapters, i, i === current ? { page: history.page, scroll: history.scroll } : {}) },
          h('span', { class: 'name', text: chapterName(c) }),
          i === current ? h('span', { class: 'here', text: `Page ${history.page + 1}` }) : null,
          c.scanlator ? h('span', { class: 'muted scan', text: c.scanlator }) : null,
          h('time', { class: 'muted', text: c.uploadDate > 0 ? formatDate(c.uploadDate) : '' })),
        local
          ? h('span', { class: 'saved', title: 'Downloaded' }, icon('check'))
          : ringOf(c),
        i === current ? h('span', { class: 'saved' }) : iconButton('flag', `Continue from ${chapterName(c)}; earlier chapters count as read`, action(async () => {
          await invoke('mark_current', { mangaId: manga.id, chapterId: c.id });
          await model.reload();
          toast(`Continuing from ${chapterName(c)}`);
        })));
    }));
  };
  const sort = button('', () => { model.newestFirst = model.newestFirst === false; label(); render(); }, { kind: 'quiet' });
  const label = () => { sort.querySelector('span').textContent = model.newestFirst === false ? 'Oldest first' : 'Newest first'; };
  label();

  const branches = [...new Set((manga.chapters || []).map((c) => c.branch))];
  const wrap = h('section', { class: 'chapter-section' });
  const find = h('input', { type: 'search', placeholder: 'Find a chapter', 'aria-label': 'Find a chapter', oninput: () => {
    const q = find.value.trim().toLowerCase();
    list.querySelectorAll('li').forEach((li) => { li.hidden = !!q && !li.querySelector('.name').textContent.toLowerCase().includes(q); });
  } });
  const branch = branches.length > 1
    ? h('select', { 'aria-label': 'Translation', value: String(branches.indexOf(model.branch)), onchange: (e) => {
      model.branch = branches[Number(e.target.value)];
      wrap.replaceWith(chapterList(model));
    } }, branches.map((b, i) => h('option', { value: String(i), text: b || 'Default translation' })))
    : null;
  const from = Math.max(current, 0);
  wrap.append(
    h('div', { class: 'toolbar' }, h('h2', { text: plural(chapters.length, 'chapter') }), h('span', { class: 'spacer' }), chapters.length > 30 ? find : null, branch, sort,
      sourceInfo(manga.source) && manga.source !== LOCAL ? menuButton(button('Download', null, { iconName: 'downloads', kind: 'quiet' }), () => [
        ['Next 5 chapters', () => download(missing(from, 5))],
        ['Next 20 chapters', () => download(missing(from, 20))],
        ['All chapters', () => download(missing(0, Infinity))],
      ]) : null),
    list);
  render();
  follow().catch(() => {});
  return wrap;
}
