// Links between a title and the user's lists on tracking websites.

import {
  action, askConfirm, button, dialog, errorText, field, h, iconButton, img, invoke, loading, menuButton, sentence, toast,
} from './core.js';

const statusName = (s) => (s === 'RE_READING' ? 'Rereading' : sentence(s));
const score = (rating) => String(Math.round(rating * 100) / 10);

/** "Tracking" on the title page; stays empty until an account is connected. */
export function trackingSection(manga) {
  const root = h('section', { class: 'tracking', hidden: true });
  async function render() {
    const links = await invoke('tracker_links', { mangaId: manga.id });
    root.hidden = !links.length;
    root.replaceChildren(h('h2', { text: 'Tracking' }), h('ul', {}, links.map((x) => trackingRow(manga, x, render))));
  }
  root.refresh = () => render().catch(() => {});
  root.refresh();
  return root;
}

function trackingRow(manga, x, render) {
  const { link } = x;
  if (!link) {
    return h('li', {}, h('strong', { text: x.title }), h('span', { class: 'muted grow', text: 'Not linked' }),
      button('Link to a list entry', action(async () => { if (await searchDialog(manga, x)) await render(); }), { kind: 'quiet' }));
  }
  const facts = [link.status ? statusName(link.status) : null, link.chapter > 0 ? `chapter ${link.chapter}` : null,
    link.rating > 0 ? `score ${score(link.rating)} of 10` : null].filter(Boolean).join(', ');
  return h('li', {}, h('strong', { text: x.title }),
    h('span', { class: 'grow' }, facts || 'Linked', link.info && link.info.name !== manga.title ? h('span', { class: 'muted', text: ` as “${link.info.name}”` }) : null,
      x.authorized ? null : h('span', { class: 'muted', text: '. Log in again in Settings to continue.' })),
    x.authorized ? button('Edit', action(async () => { if (await editDialog(x, manga)) await render(); }), { kind: 'quiet' }) : null,
    menuButton(iconButton('more', `${x.title} options`), () => [
      ...(link.info?.url ? [[`Open on ${x.title}`, () => invoke('open_external', { url: link.info.url })]] : []),
      ...(x.authorized ? [['Link to another entry', async () => { if (await searchDialog(manga, x)) await render(); }]] : []),
      ['Remove link', async () => {
        if (!await askConfirm('Remove the link?', `Rustatsu stops reporting this title to ${x.title}. The entry on your list there stays.`, 'Remove link')) return;
        await invoke('tracker_unlink', { service: x.service, mangaId: manga.id });
        await render();
      }],
    ]));
}

function thumb(url) {
  const box = h('span', { class: 'thumb' });
  if (url) box.append(h('img', { src: img('', url), alt: '', loading: 'lazy', onerror: (e) => e.target.remove() }));
  return box;
}

function searchDialog(manga, x) {
  return dialog(`Find on ${x.title}`, (close) => {
    const query = h('input', { type: 'search', value: manga.title, 'aria-label': 'Title' });
    const results = h('div', { class: 'tracker-results' });
    let run = 0;
    async function search() {
      const mine = ++run;
      results.replaceChildren(loading('Searching…'));
      try {
        const found = await invoke('tracker_search', { service: x.service, query: query.value, offset: 0 });
        if (mine !== run) return;
        found.sort((a, b) => b.isBestMatch - a.isBestMatch);
        results.replaceChildren(...found.map(result));
        if (!found.length) results.append(h('p', { class: 'muted', text: 'Nothing found. Try the original or a shorter title.' }));
      } catch (e) {
        if (mine === run) results.replaceChildren(h('p', { class: 'danger-text', text: errorText(e) }));
      }
    }
    const result = (m) => h('button', { type: 'button', onclick: action(async () => {
      await invoke('tracker_link', { service: x.service, manga: { ...manga, chapters: null }, targetId: m.id });
      toast(`Linked to “${m.name}” on ${x.title}`);
      close(true);
    }) }, thumb(m.cover), h('span', {}, h('strong', { text: m.name }), m.altName ? h('span', { class: 'muted', text: m.altName }) : null));
    search();
    return [h('form', { class: 'actions', onsubmit: (e) => { e.preventDefault(); search(); } }, query, button('Search', null)), results,
      h('div', { class: 'actions end' }, button('Cancel', () => close(false)))];
  });
}

function editDialog(x, manga) {
  const { link } = x;
  return dialog(`${x.title} entry`, (close) => {
    const status = h('select', { value: link.status || x.statuses[0] }, x.statuses.map((s) => h('option', { value: s, text: statusName(s) })));
    const now = score(link.rating);
    const scores = [...new Set([...Array.from({ length: 10 }, (_, i) => String(10 - i)), now])].filter((v) => v !== '0').sort((a, b) => b - a);
    const rating = h('select', { value: now }, h('option', { value: '0', text: 'No score' }), scores.map((v) => h('option', { value: v, text: v })));
    const comment = h('textarea', { rows: '3', text: link.comment || '' });
    const save = button('Save', null, { kind: 'primary' });
    return h('form', { class: 'stack', onsubmit: async (e) => {
      e.preventDefault();
      save.disabled = true;
      try {
        await invoke('tracker_update', { service: x.service, mangaId: manga.id, rating: Number(rating.value) / 10, status: status.value, comment: comment.value });
        close(true);
      } catch (err) {
        toast(errorText(err), 6000);
        save.disabled = false;
      }
    } }, field('Status', null, status), field('Score', null, rating), field('Note', null, comment),
    h('div', { class: 'actions end' }, button('Cancel', () => close(false), { type: 'button' }), save));
  });
}
