// Titles found by the genres of what the user reads.

import { PLACES, action, arrive, button, empty, errorBox, h, invoke, loading, mangaGrid, skeleton, timeAgo } from './core.js';
import { sourceTabs } from './sources.js';

export async function viewSuggestions(root) {
  const status = h('p', { class: 'muted', role: 'status' });
  const body = h('div');
  const refresh = button('Look again', action(search), { iconName: 'refresh', kind: 'primary' });
  root.append(h('header', { class: 'head' }, h('h1', { text: PLACES.sources }), h('div', { class: 'actions' }, refresh)), sourceTabs('suggestions'), status, body);

  async function search() {
    status.textContent = '';
    body.replaceChildren(loading('Asking up to 14 sources for titles you may like…'), skeleton('card', 12, 'Loading…', 'grid'));
    refresh.hidden = true;
    try {
      const count = await invoke('refresh_suggestions', { background: false });
      await render(count === 0);
    } catch (e) {
      await render();
      body.prepend(errorBox(e));
    }
  }

  async function render(nothing = false) {
    const { enabled, updatedAt, items } = await invoke('suggestions');
    refresh.hidden = !enabled;
    status.textContent = items.length && updatedAt ? `Found ${timeAgo(updatedAt)} from the genres of your library and history.` : '';
    if (!enabled) {
      body.replaceChildren(empty('Suggestions are off', 'Rustatsu can look for titles in the genres you read. It asks the sources you use for them; your library itself is not sent anywhere.',
        button('Turn on suggestions', action(async () => {
          await invoke('set_app_setting', { key: 'suggestions', value: 'true' });
          await search();
        }), { kind: 'primary' })));
    } else if (items.length) {
      const waited = body.querySelector('.skeleton');
      body.replaceChildren(mangaGrid(items));
      if (waited) arrive([...body.querySelectorAll('.card')]);
    } else {
      body.replaceChildren(empty('No suggestions yet', nothing
        ? 'Read something or add titles to your library first, so there are genres to go by.'
        : 'Press “Look again” to search the sources you use.'));
    }
  }
  await render();
}
