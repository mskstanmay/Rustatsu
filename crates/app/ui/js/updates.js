// New chapters of library titles.

import { PLACES, action, button, cover, empty, h, invoke, listen, plural, shown as display, sourceInfo, sourceTitle, state, timeAgo, toast } from './core.js';
import { resume } from './library.js';
import { elasticPull, progressButton } from './motion.js';

export async function viewUpdates(root) {
  const status = h('p', { class: 'muted', role: 'status' });
  const list = h('div');
  const check = button('Check now', action(async () => {
    const r = await invoke('check_updates', { background: false });
    toast(r.updated ? `${plural(r.updated, 'title has', 'titles have')} new chapters` : 'No new chapters');
    await render();
  }), { iconName: 'refresh', kind: 'primary' });
  const progress = progressButton(check);
  const markAll = button('Mark all as read', action(async () => {
    await invoke('mark_updates_read', { mangaId: null });
    window.dispatchEvent(new Event('badge'));
    await render();
  }));
  root.append(h('header', { class: 'head' }, h('h1', { text: PLACES.updates }), h('div', { class: 'actions' }, markAll, check)), status, list);

  const unlisten = await listen('tracker', ({ payload: p }) => {
    if (!root.isConnected) return unlisten();
    if (p.finished) {
      progress.end();
      return render();
    }
    progress.set(p.total ? p.done / p.total : 0);
    status.textContent = `Checking ${plural(p.total, 'title')}, ${p.done} done`;
  });

  async function render() {
    const { items, tracked, failed, lastCheck } = await invoke('updates');
    status.textContent = tracked
      ? `${plural(tracked, 'title')} checked ${timeAgo(lastCheck)}${failed ? `. ${plural(failed, 'title')} could not be reached.` : '.'}`
      : '';
    check.disabled = !tracked;
    markAll.hidden = !items.some((x) => x.unread);
    if (!items.length) {
      list.replaceChildren(tracked
        ? empty('You are up to date', 'New chapters of your library titles appear here after a check.')
        : empty('Nothing to check yet', 'Add titles to your library, and their new chapters appear here.',
          button('Browse sources', () => (location.hash = '#/sources'), { kind: 'primary' })));
      return;
    }
    list.replaceChildren(h('div', { class: 'list' }, items.map(({ manga, chapters, createdAt, unread }) => {
      const shown = chapters.slice(-3).reverse().join(', ');
      return h('div', { class: `row${unread ? ' unread' : ''}` },
        h('a', { class: 'row-main', href: `#/manga/${manga.id}`, onclick: () => state.manga.set(manga.id, manga) },
          cover(manga),
          h('div', { class: 'grow' },
            h('div', { class: 'name', text: display(manga).title }),
            h('div', { text: chapters.length > 3 ? `${shown} and ${chapters.length - 3} more` : shown }),
            h('div', { class: 'muted', text: sourceTitle(manga.source) }))),
        h('time', { class: 'muted', text: timeAgo(createdAt) }),
        sourceInfo(manga.source) ? button('Read', action(() => resume(manga)), { 'aria-label': `Read ${display(manga).title}` }) : null);
    })));
  }
  await render();
  elasticPull(document.getElementById('main'), root, {
    label: (enough) => (enough ? 'Let go to check for new chapters' : 'Pull to check for new chapters'),
    onpull: () => check.click(),
  });
}
