// Reading time per title.

import { action, askConfirm, button, empty, h, invoke, plural, prefs, shown as display, state } from './core.js';
import { historyTabs } from './library.js';

const PERIODS = [['1', 'Last 24 hours'], ['7', 'Last 7 days'], ['30', 'Last 30 days'], ['90', 'Last 3 months'], ['all', 'All time']];
/** Longer lists say little; the rest is summed up. */
const MAX_ROWS = 15;

function duration(ms) {
  const minutes = Math.round(ms / 60000);
  if (minutes < 1) return 'under a minute';
  if (minutes < 60) return `${minutes} min`;
  const rest = minutes % 60;
  return `${Math.floor(minutes / 60).toLocaleString()} h${rest ? ` ${rest} min` : ''}`;
}

export async function viewStats(root) {
  const categories = await invoke('categories');
  const period = h('select', { 'aria-label': 'Period', value: prefs.get('statsPeriod') }, PERIODS.map(([v, t]) => h('option', { value: v, text: t })));
  const category = h('select', { 'aria-label': 'Category' }, h('option', { value: '', text: 'All titles' }),
    categories.map((c) => h('option', { value: c.id, text: c.title })));
  const clear = button('Clear statistics', action(async () => {
    if (!await askConfirm('Clear statistics?', 'The reading time of all titles is deleted. Your library and history stay.', 'Clear statistics')) return;
    await invoke('clear_stats');
    await render();
  }));
  const note = h('div');
  const body = h('div');
  const tabs = historyTabs('stats');
  tabs.append(h('span', { class: 'spacer' }), category, period);
  root.append(h('header', { class: 'head' }, h('h1', { text: 'History' }), h('div', { class: 'actions' }, clear)), tabs, note, body);
  period.addEventListener('change', () => { prefs.set('statsPeriod', period.value); render(); });
  category.addEventListener('change', render);

  const row = (label, item, max, total) => {
    const share = Math.round((item.duration * 100) / total);
    return h('li', { title: `${duration(item.duration)}, ${plural(item.pages, 'page')}, ${share < 1 ? 'under 1' : share}% of the time` },
      label,
      h('span', { class: 'stat-track' }, h('span', { class: 'stat-bar', style: `width:${Math.max((item.duration * 100) / max, 0.4)}%` })),
      h('span', { class: 'stat-value', text: duration(item.duration) }),
      h('span', { class: 'stat-pages muted', text: plural(item.pages, 'page') }));
  };

  async function render() {
    const days = period.value === 'all' ? null : Number(period.value);
    const { enabled, items } = await invoke('reading_stats', { days, categoryId: category.value ? Number(category.value) : null });
    clear.hidden = !items.length;
    note.replaceChildren();
    if (!enabled) {
      const text = 'Rustatsu is not counting your reading time. If you turn it on, the numbers stay on this computer and in your backups.';
      const turnOn = button('Count reading time', action(async () => {
        await invoke('set_app_setting', { key: 'stats_on', value: 'true' });
        await render();
      }), { kind: 'primary' });
      if (!items.length) {
        body.replaceChildren(empty('No statistics yet', text, turnOn));
        return;
      }
      note.append(h('div', { class: 'note' }, h('p', { text }), turnOn));
    }
    if (!items.length) {
      body.replaceChildren(empty('Nothing read in this period', 'Choose a longer period, or read a few pages and come back.'));
      return;
    }
    const sum = (list) => list.reduce((a, x) => ({ duration: a.duration + x.duration, pages: a.pages + x.pages }), { duration: 0, pages: 0 });
    const total = sum(items);
    const shown = items.length > MAX_ROWS + 1 ? items.slice(0, MAX_ROWS) : items;
    const rest = items.slice(shown.length);
    const others = sum(rest);
    const max = Math.max(items[0].duration, others.duration, 1);
    body.replaceChildren(
      h('p', { class: 'stat-total' }, h('strong', { text: duration(total.duration) }), h('span', { class: 'muted', text: `${plural(total.pages, 'page')} of ${plural(items.length, 'title')}` })),
      h('ol', { class: 'stat-list', 'aria-label': 'Reading time by title' },
        shown.map((x) => row(h('a', { class: 'stat-name', href: `#/manga/${x.manga.id}`, text: display(x.manga).title, onclick: () => state.manga.set(x.manga.id, x.manga) }), x, max, total.duration || 1)),
        rest.length ? row(h('span', { class: 'stat-name muted', text: plural(rest.length, 'other title') }), others, max, total.duration || 1) : null));
  }
  await render();
}
