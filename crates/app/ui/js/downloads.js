// Download queue and downloaded titles.

import {
  LOCAL, action, askConfirm, button, chapterName, cover, empty, errorBox, h, iconButton, invoke, menuButton, pickFolder, plural, reload, shown,
  state, toast,
} from './core.js';
import { deleteLocal } from './manga.js';
import { openReader } from './reader.js';

const tabs = (active) => h('div', { class: 'tabs' },
  [['downloads', 'Queue'], ['downloaded', 'On this computer']].map(([name, label]) =>
    h('a', { href: `#/${name}`, 'aria-current': name === active ? 'page' : null, text: label })));

const STATUS = {
  queued: 'Waiting', downloading: 'Downloading', complete: 'Downloaded', failed: 'Failed',
  cancelled: 'Cancelled', interrupted: 'Stopped when the app closed',
};

export async function viewDownloads(root) {
  const clear = button('Clear finished', action(async () => { await invoke('clear_downloads'); await refresh(); }), { kind: 'quiet', hidden: true });
  const list = h('div', { class: 'list' });
  root.append(h('header', { class: 'head' }, h('h1', { text: 'Downloads' })), tabs('downloads'), list);
  root.querySelector('.tabs').append(h('span', { class: 'spacer' }), clear);
  let last = '';
  async function refresh() {
    const jobs = await invoke('download_jobs');
    const now = JSON.stringify(jobs);
    if (now === last) return; // Keeps focus on buttons while nothing changes.
    last = now;
    clear.hidden = jobs.every((j) => ['queued', 'downloading'].includes(j.status));
    if (!jobs.length) {
      list.replaceChildren(empty('No downloads', 'Open a title and use Download to keep chapters for reading offline.'));
      return;
    }
    list.replaceChildren(...jobs.map((job) => {
      const active = job.status === 'downloading';
      const detail = active ? `Page ${job.completed} of ${job.total}` : STATUS[job.status] || job.status;
      return h('div', { class: 'row' },
        h('div', { class: 'grow' },
          h('div', { class: 'name', text: job.chapterTitle }),
          h('div', { class: 'muted', text: job.mangaTitle }),
          active ? h('div', { class: 'progress' }, h('div', { style: `width:${job.total ? (job.completed * 100) / job.total : 0}%` })) : null,
          job.status === 'failed' && job.error ? h('div', { class: 'danger-text', text: job.error }) : null),
        h('span', { class: 'muted', text: detail }),
        ['queued', 'downloading'].includes(job.status)
          ? button('Cancel', action(async () => { await invoke('cancel_download', { id: job.id }); await refresh(); }))
          : ['interrupted', 'failed', 'cancelled'].includes(job.status)
            ? button('Retry', action(async () => { await invoke('retry_download', { id: job.id }); await refresh(); }))
            : null);
    }));
  }
  await refresh();
  const timer = setInterval(() => {
    if (!root.isConnected) clearInterval(timer);
    else refresh().catch((e) => console.warn(e));
  }, 1000);
}

/** Reads a downloaded chapter as part of the full chapter list when that is known. */
async function openLocal(manga, chapter) {
  const stored = await invoke('cached_manga', { id: manga.id });
  const at = stored?.history?.chapterId === chapter.id ? { page: stored.history.page, scroll: stored.history.scroll } : {};
  const all = stored?.manga.chapters || [];
  const listed = all.find((c) => c.id === chapter.id);
  if (!listed) {
    return openReader(manga, manga.chapters, manga.chapters.indexOf(chapter), { ...at, partial: true });
  }
  const local = new Map(manga.chapters.map((c) => [c.id, c]));
  const chapters = all.filter((c) => c.branch === listed.branch).map((c) => local.get(c.id) || c);
  return openReader(stored.manga, chapters, chapters.findIndex((c) => c.id === chapter.id), at);
}

export async function viewDownloaded(root) {
  const items = await invoke('local_downloads');
  const problems = h('div');
  const add = async (paths) => {
    if (!paths.length) return;
    toast('Copying…', 60000);
    const { imported, errors } = await invoke('import_local', { paths });
    toast(imported.length ? `${plural(imported.length, 'title')} added` : 'Nothing was added');
    if (!errors.length) return reload();
    problems.replaceChildren(errorBox(errors.join('\n')));
  };
  const importMenu = menuButton(button('Add comics', null, { iconName: 'downloads' }), () => [
    ['Files (.cbz, .zip)', async () => add(await invoke('pick_paths', { kind: 'comics', title: 'Add comics' }))],
    ['A folder with one title', async () => { const dir = await pickFolder('Add a folder with one title'); await add(dir ? [dir] : []); }],
  ]);
  root.append(h('header', { class: 'head' }, h('h1', { text: 'Downloads' }), importMenu), tabs('downloaded'), problems);
  if (!items.length) {
    root.append(empty('Nothing here yet', 'Downloaded chapters open without a connection and appear here. You can also add comic files, or choose folders to read from in the settings.',
      button('Choose folders', () => (location.hash = '#/settings/data'))));
    return;
  }
  const filter = h('input', { type: 'search', placeholder: 'Filter titles', 'aria-label': 'Filter titles', oninput: () => {
    const q = filter.value.trim().toLowerCase();
    root.querySelectorAll('.local').forEach((el) => { el.hidden = !!q && !el.querySelector('.name').textContent.toLowerCase().includes(q); });
  } });
  if (items.length > 5) root.querySelector('.tabs').append(h('span', { class: 'spacer' }), filter);
  root.append(...items.map((manga) => {
    const section = h('details', { class: 'local' },
      h('summary', { class: 'row' }, cover(manga), h('div', { class: 'grow' },
        h('div', { class: 'name', text: shown(manga).title }),
        h('div', { class: 'muted', text: plural(manga.chapters.length, 'chapter') })),
      h('a', { href: `#/manga/${manga.id}`, onclick: () => state.manga.set(manga.id, { ...manga, chapters: manga.source === LOCAL ? manga.chapters : null }), text: 'Title page' }),
      manga.removable ? iconButton('trash', `Delete ${manga.title}`, action((e) => { e.preventDefault(); return deleteLocal(manga, () => section.remove()); })) : null),
      h('ol', { class: 'chapters' }, manga.chapters.map((c, i) => {
        const row = h('li', {},
          h('button', { class: 'chapter', onclick: action(() => openLocal(manga, c)) }, h('span', { class: 'name', text: chapterName(c) })),
          manga.removable && !c.url.includes('|') && manga.source !== LOCAL ? iconButton('trash', `Delete ${chapterName(c)}`, action(async () => {
            if (!await askConfirm('Delete downloaded chapter?', `${chapterName(c)} of ${manga.title} will be removed from this computer.`, 'Delete chapter')) return;
            await invoke('delete_download', { path: c.url });
            row.remove();
            if (!section.querySelector('li')) section.remove();
            toast('Chapter deleted');
          })) : null);
        return row;
      })));
    return section;
  }));
}
