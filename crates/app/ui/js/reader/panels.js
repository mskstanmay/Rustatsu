// The panels at the side of the reader: chapters, pages, layout. One is open at a time.

import { button, chapterName, h, isAndroid, prefs } from '../core.js';
import { READER_KEYS, showKeys } from '../help.js';
import { colourControls, paint } from './colours.js';
import { PAPERS } from './logic.js';
import { pageUrl } from './page.js';
import { STRIP_MAX, STRIP_MIN } from './strip.js';

export function createPanels(r) {
  const panel = (label, cls = '') => h('aside', { class: `rpanel ${cls}`, hidden: true, 'aria-label': label });
  const panels = { chapters: panel('Chapters'), pages: panel('Pages', 'rpages'), layout: panel('Layout') };
  const all = Object.values(panels);
  const fill = {
    chapters: () => fillChapters(r, panels.chapters, () => toggle('chapters')),
    pages: () => fillPages(r, panels.pages, () => toggle('pages')),
    layout: () => fillLayout(r, panels.layout),
  };

  function toggle(name) {
    const open = panels[name].hidden;
    for (const p of all) p.hidden = true;
    if (!open) return r.body.focus();
    fill[name]();
    panels[name].hidden = false;
    (panels[name].querySelector('[aria-current]') || panels[name].querySelector('button, input'))?.focus();
  }

  return {
    all,
    toggle,
    isOpen: () => all.some((p) => !p.hidden),
    /** Closes the open panel; false if there is none. */
    close() {
      const name = Object.keys(panels).find((key) => !panels[key].hidden);
      if (name) toggle(name);
      return !!name;
    },
  };
}

const showCurrent = (panel) =>
  requestAnimationFrame(() => panel.querySelector('[aria-current]')?.scrollIntoView({ block: 'center' }));

function fillChapters(r, panel, close) {
  panel.replaceChildren(h('h2', { text: 'Chapters' }), h('ol', {}, r.chapters.map((c, i) =>
    h('li', {}, h('button', { 'aria-current': i === r.index ? 'true' : null, text: chapterName(c), onclick: () => { close(); r.open(i); } })))));
  showCurrent(panel);
}

function fillPages(r, panel, close) {
  panel.replaceChildren(h('h2', { text: 'Pages' }), h('div', { class: 'thumbs' }, r.pages.map((p, i) =>
    h('button', { 'aria-current': i === r.page ? 'true' : null, 'aria-label': `Page ${i + 1}`, onclick: () => { close(); r.goPage(i); } },
      h('img', { src: pageUrl(r, p), alt: '', loading: 'lazy', decoding: 'async' }), h('span', { text: i + 1 })))));
  showCurrent(panel);
}

function fillLayout(r, panel) {
  const redraw = () => fillLayout(r, panel);
  const modes = [['webtoon', 'One column'], ['ltr', 'Pages, left to right'], ['rtl', 'Pages, right to left']];
  const toggle = (key, label, onchange) => h('label', { class: 'check' }, h('input', { type: 'checkbox', checked: prefs.get(key),
    onchange: (e) => { prefs.set(key, e.target.checked); onchange(); } }), h('span', { text: label }));
  const pick = (key, label, choices, onchange) => h('label', {}, h('span', { text: label }), h('select', { value: prefs.get(key),
    onchange: (e) => { prefs.set(key, e.target.value); onchange(); } }, choices.map(([v, t]) => h('option', { value: v, text: t }))));
  const range = (label, attrs) => h('label', {}, h('span', { text: label }), h('input', { type: 'range', ...attrs }));
  panel.replaceChildren(...[h('h2', { text: 'Layout of this title' }),
    h('div', { class: 'segmented' }, modes.map(([v, t]) =>
      h('button', { 'aria-pressed': String(r.mode === v), text: t, onclick: () => { r.chooseMode(v); redraw(); } }))),
    r.mode === 'webtoon'
      ? [range(isAndroid ? 'Column width' : 'Column width (+ and −)', { min: STRIP_MIN, max: STRIP_MAX, step: 50, value: prefs.get('stripWidth'), oninput: (e) => r.setStripWidth(Number(e.target.value)) }),
        toggle('stripGaps', 'Space between pages', () => r.keepPlace(() => paint(r)))]
      : [pick('fit', 'Page size', [['screen', 'Fit the window'], ['width', 'Fit the width'], ['height', 'Fit the height'], ['original', 'Original size']], r.render),
        pick('doublePages', 'Two pages side by side', [['off', 'Never'], ['pairs', 'In wide windows'], ['cover', 'In wide windows, first page alone']], r.render),
        toggle('crop', 'Cut off empty borders', r.render)],
    pick('readerBackground', 'Background', Object.entries(PAPERS).map(([v, { label }]) => [v, label]), () => paint(r)),
    range('Speed when scrolling by itself', { min: 5, max: 200, step: 5, value: prefs.get('scrollSpeed'), oninput: (e) => prefs.set('scrollSpeed', Number(e.target.value)) }),
    toggle('readerInfo', 'Show page number and time', r.updateBars),
    colourControls(r, redraw), isAndroid ? [] : button('Keys of the reader (?)', () => showKeys(READER_KEYS), { kind: 'quiet' })].flat(2));
}
