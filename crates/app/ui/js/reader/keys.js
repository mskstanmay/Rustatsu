// Keys of the reader. `READER_KEYS` in help.js explains them.

import { prefs } from '../core.js';
import { READER_KEYS, showKeys } from '../help.js';
import { setZoom, turn } from './paged.js';

/** Arrow keys in a column: next page, crossing into the neighbouring chapter. */
function goNearby(r, delta) {
  const next = r.page + delta;
  if (next < 0) r.goChapter(-1, 'end');
  else if (next >= r.pages.length) r.goChapter(1);
  else r.goPage(next);
}

export const keyHandler = (r) => (e) => {
  if (e.ctrlKey || e.altKey || e.metaKey || document.querySelector('dialog[open]')) return;
  if (e.key === 'Escape') {
    if (r.panels.close()) return;
    return r.fullscreen ? r.toggleFullscreen(false) : r.close();
  }
  if (e.target.matches?.('input, select')) return;
  const strips = r.mode === 'webtoon';
  const step = r.mode === 'rtl' ? -1 : 1;
  const larger = (by) => (strips ? r.setStripWidth(prefs.get('stripWidth') + 50 * by) : setZoom(r, r.zoom * 1.25 ** by));
  const keys = {
    n: () => r.goChapter(1), p: () => r.goChapter(-1), f: () => r.toggleFullscreen(), b: () => r.toggleBookmark(),
    c: () => r.panels.toggle('chapters'), g: () => r.panels.toggle('pages'), a: () => r.setAuto(!r.auto), s: () => r.savePage(e),
    ArrowRight: () => (strips ? goNearby(r, 1) : turn(r, step)),
    ArrowLeft: () => (strips ? goNearby(r, -1) : turn(r, -step)),
    '+': () => larger(1),
    '=': () => larger(1),
    '-': () => larger(-1),
    0: () => !strips && setZoom(r, 1),
    '?': () => showKeys(READER_KEYS),
  };
  if (!strips && !e.target.closest?.('button')) {
    keys[' '] = () => turn(r, e.shiftKey ? -1 : 1);
    keys.PageDown = () => turn(r, 1);
    keys.PageUp = () => turn(r, -1);
    keys.Home = () => r.goPage(0);
    keys.End = () => r.goPage(r.pages.length - 1);
  }
  const fn = keys[e.key.length === 1 ? e.key.toLowerCase() : e.key];
  if (!fn) return;
  e.preventDefault();
  fn();
};
