// Library, reading history and bookmarks.

import {
  LOCAL, PLACES, action, askConfirm, askText, button, cover, dialog, downloadedChapters, empty, errorText, h, holdButton, icon, iconButton, img, invoke, isAdultTitle,
  mangaCard, menuButton, openManga, placeToContinue, plural, preferredBranch, prefs, reload, searchForm, shown, sourceInfo, sourceTitle, state,
  timeAgo, toast,
} from './core.js';
import { slide, tiltDrag } from './motion.js';
import { openReader } from './reader.js';
import { viewWelcome } from './welcome.js';

// ---------- continue reading ----------

/** Opens the reader where the user stopped; falls back to the title page. */
export async function resume(manga) {
  toast(`Opening ${shown(manga).title}…`);
  let details = await invoke('cached_manga', { id: manga.id });
  try {
    if (!details?.manga.chapters?.length) details = await invoke('details', { manga });
    const all = details.manga.chapters || [];
    const branch = preferredBranch(all, details.history?.chapterId);
    const local = await downloadedChapters(manga.id);
    const chapters = all.filter((c) => c.branch === branch).map((c) => local.get(c.id) || c);
    const place = placeToContinue(chapters, details.history);
    // Everything stored was read, so ask whether there is more.
    if (place && place.index === chapters.length - 1 && details.history.percent >= 1 && manga.source !== LOCAL) {
      const fresh = await invoke('details', { manga }).catch(() => null);
      const list = (fresh?.manga.chapters || []).filter((c) => c.branch === branch);
      const next = placeToContinue(list, details.history);
      if (next && next.index > place.index) return openReader(fresh.manga, list, next.index);
    }
    if (!place) return openManga(manga);
    openReader(details.manga, chapters, place.index, { page: place.page, scroll: place.scroll });
  } catch (e) {
    toast(errorText(e), 6000);
    openManga(manga);
  }
}

function position(entry, chapter) {
  if (chapter) return `${chapter}, page ${entry.page + 1}`;
  return entry.percent > 0 ? `${Math.round(entry.percent * 100)}% read` : `Page ${entry.page + 1}`;
}

/** The last titles read, laid out like a row of manga panels with slanted gutters. */
function continueStrip(items) {
  if (!items.length) return null;
  return h('section', { class: `koma koma-${items.length}`, 'aria-label': 'Continue reading' },
    items.map(({ manga: original, entry, chapter }) => {
      const manga = shown(original);
      const src = manga.largeCoverUrl || manga.coverUrl;
      const art = h('img', { src: img(manga.source, src), alt: '', draggable: 'false' });
      art.addEventListener('error', () => art.remove());
      return h('button', { class: 'koma-panel', onclick: () => resume(original) },
        art,
        h('span', { class: 'koma-text' },
          h('strong', { text: manga.title }),
          h('span', { text: `Continue: ${position(entry, chapter)}` })));
    }));
}

// ---------- library ----------

const byName = (a, b) => shown(a.manga).title.localeCompare(shown(b.manga).title, undefined, { numeric: true });
/** Port of `ListSortOrder`: name → [label, comparison]. Kotatsu stores the names per category. */
export const SORTS = {
  NEWEST: ['Recently added', (a, b) => b.addedAt - a.addedAt],
  OLDEST: ['First added', (a, b) => a.addedAt - b.addedAt],
  ALPHABETIC: ['Title', byName],
  ALPHABETIC_REVERSE: ['Title, Z to A', (a, b) => byName(b, a)],
  LAST_READ: ['Recently read', (a, b) => (b.readAt || 0) - (a.readAt || 0)],
  LONG_AGO_READ: ['Longest not read', (a, b) => (a.readAt || 0) - (b.readAt || 0)],
  NEW_CHAPTERS: ['New chapters', (a, b) => b.newChapters - a.newChapters],
  UPDATED: ['Latest release', (a, b) => b.updatedAt - a.updatedAt],
  PROGRESS: ['Most read', (a, b) => (b.percent || 0) - (a.percent || 0)],
  UNREAD: ['Least read', (a, b) => (a.percent || 0) - (b.percent || 0)],
  RATING: ['Rating', (a, b) => b.manga.rating - a.manga.rating],
};

/** Port of `ReadingProgress.isCompleted`. */
const isCompleted = (x) => x.percent >= 0.99;

/**
 * Quick filters for a list of titles. Port of the `MangaListQuickFilter`s. `items` have
 * `manga`, `percent` and maybe `newChapters`. Calls `onchange` when the choice changes.
 */
function quickFilters(items, downloaded, onchange) {
  const tests = {
    new: ['New chapters', (x) => x.newChapters > 0],
    unread: ['Not started', (x) => !(x.percent > 0)],
    completed: ['Completed', isCompleted],
    downloaded: ['Downloaded', (x) => downloaded.has(x.manga.id)],
    adult: ['18+', (x) => isAdultTitle(x.manga)],
    gone: ['Source not available', (x) => !sourceInfo(x.manga.source)],
  };
  const active = new Set();
  const chips = Object.entries(tests).filter(([, [, test]]) => items.some(test) && !items.every(test)).map(([key, [label]]) =>
    h('button', { class: 'chip', text: label, 'aria-pressed': 'false', onclick: (e) => {
      const on = !active.delete(key);
      if (on) active.add(key);
      e.target.setAttribute('aria-pressed', String(on));
      e.target.dataset.state = on ? 'in' : '';
      onchange();
    } }));
  const count = new Map();
  for (const { manga } of items) count.set(manga.source, (count.get(manga.source) || 0) + 1);
  const source = count.size > 1
    ? h('select', { 'aria-label': 'Source', onchange }, h('option', { value: '', text: 'All sources' }),
      [...count].sort((a, b) => b[1] - a[1]).map(([name, n]) => h('option', { value: name, text: `${sourceTitle(name)} (${n})` })))
    : null;
  return {
    el: chips.length || source ? h('div', { class: 'quick' }, chips, source) : null,
    matches: (x) => (!source?.value || x.manga.source === source.value) && [...active].every((key) => tests[key][1](x)),
  };
}

const downloadedIds = async () => new Set((await invoke('local_downloads').catch(() => [])).map((m) => m.id));

export async function viewLibrary(root, categoryId) {
  const [categories, history, downloaded] = await Promise.all([invoke('categories'), invoke('history', { limit: 12 }), downloadedIds()]);
  const withAll = prefs.get('showAll') && categories.length > 1;
  const current = categories.find((c) => String(c.id) === categoryId) || (withAll ? null : categories[0]);
  const name = current?.title || 'All';
  const items = await invoke('library', { categoryId: current?.id ?? null });
  if (!items.length && !history.length && categories.length === 1 && !downloaded.size) return viewWelcome(root);
  // Titles whose source is gone cannot be opened from here; they stay in History.
  const recent = history.filter((x) => sourceInfo(x.manga.source) && x.entry.percent < 1).slice(0, 3);

  const grid = h('div', { class: 'grid' });
  const filter = h('input', { type: 'search', placeholder: `Filter “${name}”`, 'aria-label': `Filter “${name}”` });
  const saved = current ? current.order : prefs.get('allSort');
  const sort = h('select', { 'aria-label': 'Sort', value: SORTS[saved] ? saved : 'NEWEST' },
    Object.entries(SORTS).map(([v, [label]]) => h('option', { value: v, text: label })));
  const picked = new Set(); // ids while choosing several titles
  let choosing = false;
  const quick = quickFilters(items, downloaded, () => render());
  const none = h('p', { class: 'muted', hidden: true, text: 'No title matches these filters.' });
  const visible = () => {
    const q = filter.value.trim().toLowerCase();
    const has = (t) => t.toLowerCase().includes(q);
    return items
      .filter((x) => quick.matches(x) && (!q || has(x.manga.title) || has(shown(x.manga).title) || x.manga.altTitles.some(has)))
      .sort((a, b) => b.pinned - a.pinned || SORTS[sort.value][1](a, b));
  };
  // Cards are made once and only moved, so covers do not load and fade in again while filtering.
  const cards = new Map();
  const cardOf = (x) => {
    let card = cards.get(x.manga.id);
    if (!card) {
      card = mangaCard(x);
      card.addEventListener('click', (e) => {
        if (!choosing) return;
        e.preventDefault();
        if (!picked.delete(x.manga.id)) picked.add(x.manga.id);
        card.setAttribute('aria-checked', String(picked.has(x.manga.id)));
        bar.update();
      });
      card.addEventListener('keydown', (e) => {
        if (!choosing || e.key !== ' ') return;
        e.preventDefault(); // A link would scroll the page.
        card.click();
      });
      if (categories.length > 1) dragToCategory(card, x);
      cards.set(x.manga.id, card);
    }
    if (choosing) {
      card.setAttribute('role', 'checkbox');
      card.setAttribute('aria-checked', String(picked.has(x.manga.id)));
    } else {
      card.removeAttribute('role');
      card.removeAttribute('aria-checked');
    }
    return card;
  };
  /** A cover can be dragged onto the name of another category. */
  const dragToCategory = (card, x) => {
    const tabs = () => root.querySelector('.tabs');
    const under = (px, py) => document.elementsFromPoint(px, py).find((el) => el.dataset?.category && el.dataset.category !== String(current?.id));
    const mark = (target) => tabs().querySelectorAll('[data-category]').forEach((el) => el.classList.toggle('over', el === target));
    tiltDrag(card, card, {
      when: () => !choosing,
      onstart: () => tabs().classList.add('targets'),
      onmove: (px, py) => mark(under(px, py)),
      onend: () => { mark(null); tabs().classList.remove('targets'); },
      ondrop: (px, py) => {
        const category = categories.find((c) => String(c.id) === under(px, py)?.dataset.category);
        if (category) moveTo(x.manga, category, current).catch((err) => toast(errorText(err), 6000));
        return !!category;
      },
    });
  };
  const render = () => {
    const list = visible();
    none.hidden = list.length > 0 || !items.length;
    grid.replaceChildren(...list.map(cardOf));
  };
  filter.addEventListener('input', render);
  sort.addEventListener('change', action(async () => {
    render();
    if (current) await invoke('set_category_order', { id: current.id, order: sort.value });
    else prefs.set('allSort', sort.value);
  }));

  const chosen = () => items.filter((x) => picked.has(x.manga.id));
  const bar = selectionBar(chosen, visible, picked, () => { choosing = false; picked.clear(); bar.el.hidden = true; render(); }, render);
  const more = menuButton(iconButton('more', 'Library options'), () => [
    ...(items.length ? [['Choose several titles', () => { choosing = true; bar.el.hidden = false; bar.update(); render(); }]] : []),
    ['Manage categories', manageCategories],
    ['New category', newCategory],
    ...(current ? [
      [current.track ? 'Stop checking for new chapters' : 'Check for new chapters', async () => {
        await invoke('set_category_track', { id: current.id, track: !current.track });
        toast(current.track ? `“${current.title}” is no longer checked` : `“${current.title}” is now checked for new chapters`);
        reload();
      }],
    ] : []),
    ...(items.length ? [['Open a random title', () => {
      const list = visible();
      if (list.length) openManga(list[Math.floor(Math.random() * list.length)].manga);
    }]] : []),
  ]);

  const tab = (href, label, on, category) => h('a', { href, 'aria-current': on ? 'page' : null, 'data-category': category, text: label });
  root.append(
    h('header', { class: 'head' }, h('h1', { text: PLACES.library }), searchForm()),
    continueStrip(recent) || '',
    h('div', { class: 'tabs' },
      withAll ? tab('#/library/all', 'All', !current) : null,
      categories.map((c) => tab(`#/library/${c.id}`, c.title, c.id === current?.id, c.id)),
      more, h('span', { class: 'spacer' }),
      items.length > 1 ? [filter, sort] : null),
    quick.el || '', bar.el);
  if (items.length) root.append(none, grid);
  else {
    root.append(empty(`Nothing in “${name}” yet`, 'Search for a title and press “Add to library” on its page, or import your Kotatsu backup.',
      button('Search', () => (location.hash = '#/search'), { kind: 'primary' }),
      button('Browse sources', () => (location.hash = '#/sources')),
      button('Import a backup', () => (location.hash = '#/settings/data'))));
  }
  render();
}

/** Puts a title into `category`: out of the one on screen, or in addition when all titles are shown. */
async function moveTo(manga, category, from) {
  const before = (await invoke('cached_manga', { id: manga.id }))?.categories || [];
  const after = [...new Set([...before.filter((id) => id !== from?.id), category.id])];
  await saveCategories(manga, before, after);
  toast(from ? `Moved to “${category.title}”` : `Added to “${category.title}”`, 6000, async () => {
    await saveCategories(manga, after, before);
    reload();
  });
  reload();
}

/** What can be done with several titles at once. */
function selectionBar(chosen, visible, picked, done, render) {
  const label = h('strong');
  const run = (fn) => action(async () => {
    const list = chosen();
    if (!list.length) return toast('Choose some titles first.');
    if (await fn(list) !== false) reload();
  });
  const el = h('div', { class: 'note', hidden: true }, label, h('span', { class: 'spacer' }),
    button('All', () => { for (const x of visible()) picked.add(x.manga.id); update(); render(); }, { kind: 'quiet' }),
    button('Pin or unpin', run(async (list) => {
      const pinned = !list.every((x) => x.pinned);
      for (const x of list) await invoke('set_favourite_pinned', { mangaId: x.manga.id, pinned });
    })),
    button('Categories', run(async (list) => {
      const known = [];
      for (const x of list) known.push((await invoke('cached_manga', { id: x.manga.id }))?.categories || []);
      const common = known[0].filter((id) => known.every((ids) => ids.includes(id)));
      const ids = await askCategories(common);
      if (!ids) return false;
      for (const [i, x] of list.entries()) await saveCategories(x.manga, known[i], ids);
      return true;
    })),
    button('Mark as read', run(async (list) => {
      let failed = 0;
      for (const x of list) if (!await markCompleted(x.manga).catch(() => false)) failed += 1;
      if (failed) toast(`${plural(failed, 'title')} could not be marked: their chapters are not known yet.`, 6000);
    })),
    button('Remove', run(async (list) => {
      if (!await askConfirm('Remove from library?', `${plural(list.length, 'title')} will leave your library. Reading history is kept.`, 'Remove')) return false;
      for (const x of list) await saveCategories(x.manga, (await invoke('cached_manga', { id: x.manga.id }))?.categories || [], []);
      return true;
    })),
    button('Done', done, { kind: 'primary' }));
  const update = () => { label.textContent = `${plural(picked.size, 'title')} chosen`; };
  return { el, update };
}

/** Port of `MarkAsReadUseCase`: puts the reading position at the end of the last chapter. */
export async function markCompleted(manga) {
  if (await invoke('mark_completed', { mangaId: manga.id })) return true;
  // The chapters are not stored yet.
  await invoke('details', { manga });
  return invoke('mark_completed', { mangaId: manga.id });
}

/** Lets the user drag `row` by its grip to another place among `rows`. `save` is called when it was dropped there. */
function dragRow(rows, row, grip, save) {
  const others = () => [...rows.children].filter((el) => el !== row);
  const put = (next) => row.nextElementSibling !== next && slide(others(), () => rows.insertBefore(row, next));
  let home = null;
  tiltDrag(grip, row, {
    onstart: () => { home = row.nextElementSibling; },
    onmove: (_, y) => {
      const at = y - rows.getBoundingClientRect().top;
      // Not the drawn places: those are still moving.
      put(others().find((el) => at < el.offsetTop - rows.offsetTop + el.offsetHeight / 2) || null);
    },
    ondrop: () => { if (row.nextElementSibling !== home) save(); return true; },
    onend: (dropped) => dropped || put(home),
  });
}

/** Dialog to add, order, rename, hide and delete categories. */
async function manageCategories() {
  let list = await invoke('categories');
  await dialog('Categories', (close) => {
    const rows = h('div', { class: 'list' });
    const reread = async () => { list = await invoke('categories'); draw(); };
    const move = (i, by) => action(async () => {
      const ids = list.map((c) => c.id);
      ids.splice(i + by, 0, ...ids.splice(i, 1));
      await invoke('reorder_categories', { ids });
      await reread();
    });
    const rowOf = (c, i) => {
      const grip = h('span', { class: 'grip', title: 'Drag to change the order', hidden: list.length < 2 }, icon('grip'));
      const row = h('div', { class: 'row', 'data-id': c.id }, grip,
        h('div', { class: 'grow name', text: c.title }),
        h('label', { class: 'check' }, h('input', { type: 'checkbox', checked: c.showInLibrary, onchange: action(async (e) => {
          await invoke('set_category_visible', { id: c.id, visible: e.target.checked });
          c.showInLibrary = e.target.checked;
        }) }), h('span', { text: 'Under “All”' })),
        iconButton('up', `Move ${c.title} up`, move(i, -1), { disabled: i === 0 }),
        iconButton('down', `Move ${c.title} down`, move(i, 1), { disabled: i === list.length - 1 }),
        iconButton('edit', `Rename ${c.title}`, action(async () => {
          const title = await askText('Rename category', { value: c.title, label: 'Category name', confirm: 'Rename' });
          if (!title) return;
          await invoke('rename_category', { id: c.id, title });
          await reread();
        })),
        holdButton(iconButton('trash', `Delete ${c.title}`, null, { disabled: list.length < 2 }), {
          title: 'Delete category?', text: `Titles that are only in “${c.title}” will leave your library. Reading history is kept.`, confirm: 'Delete category',
        }, async () => {
          await invoke('delete_category', { id: c.id });
          await reread();
        }));
      dragRow(rows, row, grip, async () => {
        const ids = [...rows.children].map((el) => list.find((x) => String(x.id) === el.dataset.id).id);
        await invoke('reorder_categories', { ids }).catch((err) => toast(errorText(err), 6000));
        await reread();
      });
      return row;
    };
    const draw = () => rows.replaceChildren(...list.map(rowOf));
    draw();
    const name = h('input', { type: 'text', placeholder: 'New category', 'aria-label': 'New category' });
    const add = action(async () => {
      const title = name.value.trim();
      name.value = ''; // At once, so a second Enter does not add it twice.
      name.focus();
      if (!title) return;
      try {
        await invoke('create_category', { title });
      } catch (err) {
        name.value = title;
        throw err;
      }
      await reread();
    });
    return [rows,
      h('form', { class: 'actions', onsubmit: (e) => { e.preventDefault(); add(e); } }, name, button('Add')),
      h('div', { class: 'actions end' }, button('Done', () => close(), { kind: 'primary' }))];
  });
  reload();
}

async function newCategory() {
  const title = await askText('New category', { label: 'Category name', confirm: 'Create' });
  if (!title) return null;
  const c = await invoke('create_category', { title });
  location.hash = `#/library/${c.id}`;
  return c;
}

/** Asks for categories; null if cancelled. */
async function askCategories(selected) {
  const categories = await invoke('categories');
  const result = await dialog(selected.length ? 'Categories of this title' : 'Add to library', (close) => {
    const boxes = categories.map((c) => [c.id, h('input', { type: 'checkbox', checked: selected.includes(c.id) || (!selected.length && c === categories[0]) })]);
    const fresh = h('input', { type: 'text', placeholder: 'New category', 'aria-label': 'New category' });
    return h('form', { class: 'stack', onsubmit: (e) => {
      e.preventDefault();
      close({ ids: boxes.filter(([, b]) => b.checked).map(([id]) => id), fresh: fresh.value.trim() });
    } },
    boxes.map(([id, box]) => h('label', { class: 'check' }, box, h('span', { text: categories.find((c) => c.id === id).title }))),
    fresh,
    h('div', { class: 'actions end' },
      selected.length ? button('Remove from library', () => close({ ids: [], fresh: '' }), { type: 'button' }) : null,
      button('Save', null, { kind: 'primary' })));
  });
  if (!result) return null;
  const ids = [...result.ids];
  if (result.fresh) ids.push((await invoke('create_category', { title: result.fresh })).id);
  return ids;
}

async function saveCategories(manga, before, after) {
  for (const id of new Set([...after, ...before])) {
    if (after.includes(id) !== before.includes(id)) {
      await invoke('set_favourite', { manga, categoryId: id, favourite: after.includes(id) });
    }
  }
}

/**
 * Lets the user choose the categories of a title. Resolves with the new ids. With a single category there is nothing
 * to choose when adding. `onundo` is called after the user took the change back.
 */
export async function chooseCategories(manga, selected, onundo) {
  const all = selected.length ? [] : await invoke('categories');
  const ids = all.length === 1 ? [all[0].id] : await askCategories(selected);
  if (!ids) return selected;
  await saveCategories(manga, selected, ids);
  if (!!ids.length !== !!selected.length) {
    toast(ids.length ? 'Added to your library' : 'Removed from your library', 6000, async () => {
      await saveCategories(manga, ids, selected);
      onundo(selected);
    });
  }
  return ids;
}

// ---------- history ----------

export const historyTabs = (active) => h('div', { class: 'tabs' },
  [['history', 'Reading history'], ['bookmarks', 'Bookmarks'], ['stats', 'Reading time']].map(([name, label]) =>
    h('a', { href: `#/${name}`, 'aria-current': name === active ? 'page' : null, text: label })));

function dayLabel(ms) {
  const day = (t) => new Date(t).setHours(0, 0, 0, 0);
  const days = Math.round((day(Date.now()) - day(ms)) / 86400000);
  if (days <= 0) return 'Today';
  if (days === 1) return 'Yesterday';
  if (days < 7) return 'This week';
  return new Date(ms).toLocaleDateString(undefined, { month: 'long', year: 'numeric' });
}

export async function viewHistory(root) {
  const [entries, library, downloaded] = await Promise.all([invoke('history', { limit: 2000 }), invoke('library', { categoryId: null }), downloadedIds()]);
  const inLibrary = new Map(library.map((x) => [x.manga.id, x]));
  const items = entries.map((x) => ({
    ...x, percent: x.entry.percent, readAt: x.entry.updatedAt, addedAt: x.entry.createdAt,
    newChapters: inLibrary.get(x.manga.id)?.newChapters || 0, updatedAt: inLibrary.get(x.manga.id)?.updatedAt || 0,
  }));
  root.append(h('header', { class: 'head' }, h('h1', { text: 'History' })), historyTabs('history'));
  if (!items.length) {
    root.append(empty('No reading history yet', 'Chapters you open appear here, so you can pick up where you stopped.',
      button('Browse sources', () => (location.hash = '#/sources'), { kind: 'primary' })));
    return;
  }
  const filter = h('input', { type: 'search', placeholder: 'Filter history', 'aria-label': 'Filter history' });
  const sort = h('select', { 'aria-label': 'Sort', value: prefs.get('historySort'), onchange: () => { prefs.set('historySort', sort.value); render(); } },
    ['LAST_READ', 'LONG_AGO_READ', 'NEWEST', 'OLDEST', 'PROGRESS', 'UNREAD', 'ALPHABETIC', 'ALPHABETIC_REVERSE', 'NEW_CHAPTERS', 'UPDATED']
      .map((v) => h('option', { value: v, text: v === 'NEWEST' ? 'Last started' : v === 'OLDEST' ? 'First started' : SORTS[v][0] })));
  const quick = quickFilters(items, downloaded, () => render());
  root.querySelector('.tabs').append(h('span', { class: 'spacer' }), filter, sort, iconButton('trash', 'Clear history', action(clearHistory)));
  const list = h('div');
  root.append(quick.el || '', list);

  const rows = new Map(); // Made once, like the cards of the library.
  const rowOf = (item) => {
    if (!rows.has(item)) rows.set(item, row(item));
    return rows.get(item);
  };
  const row = (item) => {
    const { entry, manga, chapter } = item;
    const available = !!sourceInfo(manga.source);
    const el = h('div', { class: 'row' },
      h('a', { class: 'row-main', href: `#/manga/${manga.id}`, onclick: () => state.manga.set(manga.id, manga) },
        cover(manga),
        h('div', { class: 'grow' },
          h('div', { class: 'name', text: shown(manga).title }),
          h('div', { class: 'muted', text: position(entry, chapter) }),
          h('div', { class: 'muted', text: available ? sourceTitle(manga.source) : `${sourceTitle(manga.source)} (not available)` }))),
      h('time', { class: 'muted', text: timeAgo(entry.updatedAt) }),
      available
        ? button('Continue', action(() => resume(manga)))
        : button('Find elsewhere', () => findElsewhere(manga)),
      iconButton('close', `Remove ${manga.title} from history`, action(async () => {
        await removeHistory(manga, () => { items.push(item); render(); });
        items.splice(items.indexOf(item), 1);
        render();
      })));
    return el;
  };
  const render = () => {
    const q = filter.value.trim().toLowerCase();
    const groups = new Map();
    // Port of `isGroupingSupported`, as far as days make sense.
    const byDay = { LAST_READ: (x) => dayLabel(x.readAt), LONG_AGO_READ: (x) => dayLabel(x.readAt), NEWEST: (x) => dayLabel(x.addedAt), OLDEST: (x) => dayLabel(x.addedAt) }[sort.value];
    for (const item of [...items].sort(SORTS[sort.value][1])) {
      if (!quick.matches(item) || (q && !shown(item.manga).title.toLowerCase().includes(q))) continue;
      const label = byDay ? byDay(item) : '';
      if (!groups.has(label)) groups.set(label, []);
      groups.get(label).push(rowOf(item));
    }
    list.replaceChildren(...[...groups].map(([label, group]) => h('section', {}, label ? h('h2', { text: label }) : null, h('div', { class: 'list' }, group))));
    if (!groups.size) list.append(h('p', { class: 'muted', text: items.length ? 'No title matches this filter.' : 'Your reading history is empty.' }));
  };
  filter.addEventListener('input', render);
  render();
}

/** Forgets where the user stopped in a title, with a way back. Port of Kotatsu's undo message. */
export async function removeHistory(manga, onundo) {
  await invoke('remove_history', { mangaId: manga.id });
  toast(`${shown(manga).title} removed from history`, 8000, async () => {
    await invoke('restore_history', { mangaId: manga.id });
    onundo();
  });
}

/** Port of `HistoryListMenuProvider`'s clear dialog. */
async function clearHistory() {
  const choice = await dialog('Clear history', (close) => {
    const span = h('select', { 'aria-label': 'What to clear', autofocus: true },
      [['2', 'The last 2 hours'], ['24', 'The last day'], ['168', 'The last week'], ['all', 'Everything'], ['keep', 'Everything not in the library']]
        .map(([v, t]) => h('option', { value: v, text: t })));
    return h('form', { class: 'stack', onsubmit: (e) => { e.preventDefault(); close(span.value); } }, span,
      h('p', { class: 'muted', text: 'Rustatsu forgets where you stopped in these titles. This cannot be undone.' }),
      h('div', { class: 'actions end' }, button('Cancel', () => close(null), { type: 'button' }), button('Clear', null, { kind: 'primary' })));
  });
  if (!choice) return;
  const hours = Number(choice);
  const count = await invoke('clear_history', { since: hours ? Date.now() - hours * 3600 * 1000 : 0, keepLibrary: choice === 'keep' });
  toast(`${plural(count, 'title')} removed from history`);
  reload();
}

/** Searches every source for a title, offering to move its progress over. */
export function findElsewhere(manga) {
  state.replacing = manga;
  location.hash = `#/search/${encodeURIComponent(manga.title)}`;
}

// ---------- bookmarks ----------

export async function viewBookmarks(root) {
  const groups = await invoke('bookmarks');
  root.append(h('header', { class: 'head' }, h('h1', { text: 'History' })), historyTabs('bookmarks'));
  if (!groups.length) {
    root.append(empty('No bookmarks yet', 'Press B while reading, or use the bookmark button in the reader, to keep a page.'));
    return;
  }
  root.append(h('div', { class: 'flow' }, groups.map(({ manga, bookmarks }) => {
    const pages = h('div', { class: 'pages' });
    const section = h('section', {},
      h('h2', {}, h('a', { href: `#/manga/${manga.id}`, onclick: () => state.manga.set(manga.id, manga), text: shown(manga).title })), pages);
    pages.append(...bookmarks.map((b) => {
      const label = h('span', { text: `Page ${b.page + 1}` });
      const item = h('div', { class: 'page-thumb' },
        h('button', { class: 'thumb-btn', title: `Open page ${b.page + 1}`, onclick: action(() => openBookmark(manga, b)) },
          cover({ title: `Page ${b.page + 1}`, coverUrl: b.imageUrl, source: manga.source })),
        h('div', { class: 'thumb-foot' }, label, iconButton('trash', 'Remove bookmark', action(async () => {
          await invoke('remove_bookmark', { mangaId: manga.id, pageId: b.pageId });
          item.remove();
          if (!pages.children.length) section.remove();
        }))));
      return item;
    }));
    return section;
  })));
}

async function openBookmark(manga, bookmark) {
  let details = await invoke('cached_manga', { id: manga.id });
  const has = () => details?.manga.chapters?.some((c) => c.id === bookmark.chapterId);
  if (!has()) details = await invoke('details', { manga });
  if (!has()) throw new Error('The bookmarked chapter is no longer listed by this source.');
  const all = details.manga.chapters;
  const branch = all.find((c) => c.id === bookmark.chapterId).branch;
  const chapters = all.filter((c) => c.branch === branch);
  await openReader(details.manga, chapters, chapters.findIndex((c) => c.id === bookmark.chapterId), { page: bookmark.page });
}
