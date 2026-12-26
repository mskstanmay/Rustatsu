// New chapters of library titles.

import { action, button, cover, empty, h, invoke, listen, plural, shown as display, sourceTitle, state, timeAgo, toast } from './core.js';

export async function viewUpdates(root) {
  const status = h('p', { class: 'muted', role: 'status' });
  const bar = h('div', { class: 'progress', hidden: true }, h('div'));
  const list = h('div');
  const check = button('Check now', action(async () => {
    const r = await invoke('check_updates', { background: false });
    toast(r.updated ? `${plural(r.updated, 'title has', 'titles have')} new chapters` : 'No new chapters');
    await render();
  }), { iconName: 'refresh', kind: 'primary' });
  const markAll = button('Mark all as read', action(async () => {
    await invoke('mark_updates_read', { mangaId: null });
    window.dispatchEvent(new Event('badge'));
    await render();
  }));
  root.append(h('header', { class: 'head' }, h('h1', { text: 'Updates' }), h('div', { class: 'actions' }, markAll, check)), status, bar, list);

  const unlisten = await listen('tracker', ({ payload: p }) => {
    if (!root.isConnected) return unlisten();
    bar.hidden = p.finished;
    bar.firstChild.style.width = `${p.total ? (p.done * 100) / p.total : 0}%`;
    if (p.finished) render();
    else status.textContent = `Checking ${plural(p.total, 'title')}, ${p.done} done`;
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
        h('time', { class: 'muted', text: timeAgo(createdAt) }));
    })));
  }
  await render();
}
