// The keys of the app. The page about them and the "?" key show the same lists.

import { button, dialog, h, isMac } from './core.js';

const command = isMac ? '⌘' : 'Ctrl';
export const APP_KEYS = [[`${command} K, /`, 'Search all sources'], [isMac ? '⌘ [' : 'Alt ←', 'Back'], ['?', 'This list']];
export const READER_KEYS = [['← →', 'Previous or next page'], ['Space', 'Further down, or next page'], ['N, P', 'Next or previous chapter'],
  ['+ − 0', 'Larger, smaller, normal size'], ['A', 'Scroll by itself'], ['G', 'All pages'], ['C', 'Chapters'], ['B', 'Bookmark the page'],
  ['S', 'Save the page'], ['F', 'Full screen'], ['?', 'This list'], ['Esc', 'Close the reader']];

export const keyList = (keys) => h('dl', { class: 'keys' }, keys.map(([k, v]) => h('div', {}, h('dt', { text: k }), h('dd', { text: v }))));

export const showKeys = (keys) => dialog('Keys', (close) => [keyList(keys), h('div', { class: 'actions end' }, button('Close', () => close(), { kind: 'primary' }))]);
