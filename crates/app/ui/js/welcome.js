// The library of someone who just installed the app: what it is for, and the ways to begin.

import { DEVICE, button, field, h, loadSettings, prefs, searchForm, settingToggle, state } from './core.js';
import { languageSelect, visibleSources } from './sources.js';

export async function viewWelcome(root) {
  await loadSettings();
  const { sources } = await visibleSources();
  const lang = languageSelect(sources);
  lang.addEventListener('change', () => prefs.set('lang', lang.value));
  const way = (title, text, label, go) => h('li', {}, h('div', { class: 'grow' }, h('h2', { text: title }), h('p', { class: 'muted', text })), button(label, go));
  root.append(h('div', { class: 'welcome' },
    h('h1', { text: 'Welcome to Rustatsu' }),
    h('p', { class: 'lead', text: 'Read manga, manhwa and comics from many websites in one place. Titles you add wait for you here, and Rustatsu remembers where you stopped.' }),
    searchForm('', null, { large: true }),
    h('ul', { class: 'ways' },
      way('Look around', 'See what the websites offer, by genre or popularity.', 'Browse sources', () => (location.hash = '#/sources')),
      way('Coming from Kotatsu?', 'A backup brings your library, history and bookmarks along.', 'Import a backup', () => (location.hash = '#/settings/data')),
      way(`Comics on ${DEVICE}`, 'Read CBZ and ZIP files you already have.', 'Add files', () => (location.hash = '#/downloaded'))),
    h('section', { class: 'settings' }, h('h2', { text: 'Before you begin' }),
      field('Language you read', 'You can change it wherever sources are listed.', lang),
      field('Hide 18+ sources and titles', null, settingToggle(state.settings, 'no_nsfw', false)))));
}
