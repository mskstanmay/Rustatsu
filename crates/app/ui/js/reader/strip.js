// "One column": every page at full width in one long column; the next chapter is appended when
// the end comes near.

import { browserButton, button, chapterName, errorBox, h } from '../core.js';
import { elasticPull } from '../motion.js';
import { pageBox } from './page.js';

export const STRIP_MIN = 400;
export const STRIP_MAX = 1600;

/** Shows the pages of `r` as a column. Returns `{ goTo, release, destroy }`. */
export function showStrip(r) {
  const { body, chapters } = r;
  body.className = 'rbody webtoon';
  const column = h('div', { class: 'strip' });
  const segments = []; // One per chapter: { index, pages, boxes, tail }
  let target = null; // Place to hold while images above it are still loading.
  let appending = false;

  const watcher = new IntersectionObserver((entries) => {
    for (const e of entries) if (e.isIntersecting) { watcher.unobserve(e.target); e.target.load(); }
  }, { root: body, rootMargin: '200% 0px' });

  /** The height in the window where the user is taken to be reading. */
  const line = () => body.getBoundingClientRect().top + body.clientHeight * 0.4;

  function apply() {
    const seg = segments.find((s) => s.index === target.index);
    const box = seg?.boxes[target.page];
    if (!box) return;
    if (seg === segments[0] && !target.page && !target.scroll) { body.scrollTop = 0; return; }
    // The very start of a page aligns with the top; other places with the reading line.
    const offset = target.scroll > 0 ? box.offsetHeight * target.scroll - body.clientHeight * 0.4 : 0;
    body.scrollTop += box.getBoundingClientRect().top - body.getBoundingClientRect().top + offset;
  }
  const onsize = () => target && apply();
  const release = () => { target = null; };

  function goTo(index, page, scroll = 0) {
    target = { index, page, scroll };
    Object.assign(r, { index, page, scroll, pages: segments.find((s) => s.index === index)?.pages || r.pages });
    apply();
    r.updateBars();
  }

  function add(index, pages) {
    const boxes = pages.map((p, i) => pageBox(r, p, i, onsize));
    const last = index >= chapters.length - 1;
    const tail = h('div', { class: 'chapter-end' },
      h('p', { text: last ? `End of ${chapterName(chapters[index])}. This is the latest chapter.` : `End of ${chapterName(chapters[index])}` }),
      last ? button('Close', () => r.close()) : h('p', { class: 'next-up', text: `Next: ${chapterName(chapters[index + 1])}` }));
    segments.push({ index, pages, boxes, tail });
    column.append(h('section', { 'data-chapter': index }, boxes), tail);
    boxes.forEach((b) => watcher.observe(b));
  }

  async function appendNext() {
    const from = segments.at(-1);
    if (appending || from.index >= chapters.length - 1) return;
    appending = true;
    try {
      const pages = await r.loadPages(from.index + 1);
      if (!column.isConnected) return;
      if (!pages.length) throw new Error('The next chapter has no pages.');
      add(from.index + 1, pages);
      appending = false;
    } catch (e) {
      if (!column.isConnected) return;
      // Stays `appending` until the user retries, so scrolling does not hammer the site.
      const retry = () => { box.remove(); appending = false; appendNext(); };
      const box = errorBox(e, browserButton(e, retry), button('Try again', retry));
      from.tail.append(box);
    }
  }

  /** Which page crosses the reading line, and how far into it. */
  function locate() {
    const y = line();
    let hit = null;
    for (const seg of segments) {
      for (let i = 0; i < seg.boxes.length; i++) {
        const rect = seg.boxes[i].getBoundingClientRect();
        if (rect.top > y && hit) return hit;
        hit = { seg, page: i, scroll: Math.min(Math.max((y - rect.top) / (rect.height || 1), 0), 1) };
        if (rect.bottom > y) return hit;
      }
    }
    return hit;
  }

  let lastTop = 0;
  let frame = 0;
  const onscroll = () => {
    frame ||= requestAnimationFrame(() => {
      frame = 0;
      if (!column.isConnected) return;
      const at = body.scrollTop;
      if (!target) {
        if (at > lastTop + 4) r.hideBars();
        else if (at < lastTop - 40) r.showBars();
        const hit = locate();
        if (hit && (hit.seg.index !== r.index || hit.page !== r.page || Math.abs(hit.scroll - r.scroll) > 0.01)) {
          Object.assign(r, { index: hit.seg.index, page: hit.page, scroll: hit.scroll, pages: hit.seg.pages });
          r.updateBars();
          r.saveSoon();
        }
      }
      lastTop = at;
      if (body.scrollHeight - at - body.clientHeight < body.clientHeight * 2) appendNext();
    });
  };
  body.addEventListener('scroll', onscroll, { passive: true });
  const inputs = ['wheel', 'pointerdown', 'touchstart', 'keydown'];
  inputs.forEach((n) => body.addEventListener(n, release, { passive: true }));
  body.onclick = (e) => { if (!e.target.closest('button')) r.toggleBars(); };

  add(r.index, r.pages);
  body.replaceChildren(column);
  goTo(r.index, r.page, r.scroll);
  let first = true;
  const sizeWatch = new ResizeObserver(() => { if (first) first = false; else r.keepPlace(() => {}); });
  sizeWatch.observe(body);
  onscroll();
  const endPull = elasticPull(body, column, {
    area: body,
    label: (enough) => (r.index === 0 ? 'This is the first chapter' : enough ? 'Let go for the previous chapter' : `Pull for ${chapterName(chapters[r.index - 1])}`),
    onpull: () => { if (r.index > 0) r.goChapter(-1, 'end'); },
  });

  return {
    goTo,
    release,
    destroy() {
      watcher.disconnect();
      sizeWatch.disconnect();
      endPull();
      cancelAnimationFrame(frame);
      body.removeEventListener('scroll', onscroll);
      inputs.forEach((n) => body.removeEventListener(n, release));
    },
  };
}
