// Colours of the pages and the background of the reader.

import { button, h, prefs, toast } from '../core.js';
import { PAPERS, PLAIN, colourFilter, isPlain } from './logic.js';

/** What was set for this title, else what was set for all. */
const colours = (r) => (isPlain(r.own) ? { ...PLAIN, ...prefs.get('colours') } : r.own);

export function paint(r) {
  const paper = PAPERS[prefs.get('readerBackground')] || PAPERS.black;
  r.el.style.setProperty('--colours', colourFilter(colours(r)));
  r.el.style.setProperty('--paper', paper.paper);
  r.el.style.setProperty('--on-paper', paper.text);
  r.el.style.setProperty('--on-paper-muted', paper.muted);
  r.el.classList.toggle('gaps', prefs.get('stripGaps'));
}

let timer;
function setColours(r, change) {
  Object.assign(r.own, isPlain(r.own) ? colours(r) : {}, change);
  paint(r);
  clearTimeout(timer);
  timer = setTimeout(r.saveOwn, 400);
}

/** Controls for the layout panel; `redraw` shows them again with new values. */
export function colourControls(r, redraw) {
  const c = colours(r);
  const slide = (key, label) => h('label', {}, h('span', { text: label }), h('input', { type: 'range', min: -0.9, max: 0.9, step: 0.05, value: c[key] || 0,
    oninput: (e) => setColours(r, { [key]: Number(e.target.value) }) }));
  const tick = (key, label) => h('label', { class: 'check' }, h('input', { type: 'checkbox', checked: c[key], onchange: (e) => setColours(r, { [key]: e.target.checked }) }), h('span', { text: label }));
  return [h('h2', { text: 'Colours of this title' }), slide('brightness', 'Brightness'), slide('contrast', 'Contrast'),
    tick('invert', 'Invert'), tick('grayscale', 'Black and white'), tick('book', 'Paper tone'),
    h('div', { class: 'actions' },
      button('Use for all titles', () => {
        const now = colours(r);
        prefs.set('colours', Object.fromEntries(Object.keys(PLAIN).map((key) => [key, now[key]])));
        setColours(r, PLAIN);
        toast('These colours now apply to all titles without their own');
      }, { kind: 'quiet' }),
      button('Reset', () => { prefs.set('colours', null); setColours(r, PLAIN); redraw(); }, { kind: 'quiet' }))];
}
