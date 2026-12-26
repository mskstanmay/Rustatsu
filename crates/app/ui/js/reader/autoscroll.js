// Scrolling by itself. Port of `ScrollTimer`: a column moves on steadily, pages turn after a while.

import { prefs, toast } from '../core.js';
import { spreadNow, turn } from './paged.js';

/** Returns a function that switches it on or off; `onchange` is told about every change. */
export function createAutoScroll(r, onchange) {
  let frame = 0;
  return function setAuto(on) {
    r.auto = on;
    onchange(on);
    cancelAnimationFrame(frame);
    if (!on) return;
    toast('Scrolling by itself. Press A to stop, change the speed under Layout.');
    let before = performance.now();
    let rest = 0; // Parts of a pixel, or milliseconds on the page.
    let page = null;
    const step = (now) => {
      if (r.closed || !r.auto) return;
      frame = requestAnimationFrame(step);
      const passed = Math.min(now - before, 100);
      before = now;
      if (r.panels.isOpen() || document.querySelector('dialog[open]') || !r.pages.length) return;
      const speed = prefs.get('scrollSpeed');
      const lastChapter = r.index >= r.chapters.length - 1;
      if (r.mode === 'webtoon') {
        if (!r.strip) return;
        rest += (speed * passed) / 1000;
        const whole = Math.floor(rest);
        if (!whole) return;
        rest -= whole;
        r.strip.release();
        const at = r.body.scrollTop;
        r.body.scrollTop += whole;
        if (r.body.scrollTop === at && lastChapter) setAuto(false);
        return;
      }
      if (page !== r.pages[r.page]) [page, rest] = [r.pages[r.page], 0];
      if (r.body.querySelector('.pending')) return;
      rest += passed;
      if (rest < 360000 / speed) return;
      rest = 0;
      if (lastChapter && spreadNow(r).at(-1) >= r.pages.length - 1) setAuto(false);
      else turn(r, 1);
    };
    frame = requestAnimationFrame(step);
  };
}
