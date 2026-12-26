// "Pages": one page, or two side by side, at a time. Drawn anew for every turn.

import { h, prefs } from '../core.js';
import { settle } from '../motion.js';
import { watchFingers } from './fingers.js';
import { spreadOf, swipeTurn, tapAction } from './logic.js';
import { pageBox, pageUrl } from './page.js';

const MAX_ZOOM = 5;

/** Pages shown together with the current one. */
export const spreadNow = (r) => spreadOf(r.pages, r.page,
  { setting: prefs.get('doublePages'), landscape: window.innerWidth >= window.innerHeight, wide: r.wide });

function noteWide(r, image, id) {
  if (image.naturalWidth <= image.naturalHeight || r.wide.has(id)) return false;
  r.wide.add(id);
  return true;
}

/** Shows the current page of `r`. Returns `{ destroy }`. */
export function showPaged(r) {
  const { body } = r;
  const spread = spreadNow(r);
  r.page = spread[0];
  r.updateBars();
  body.className = `rbody paged fit-${prefs.get('fit')}${spread.length > 1 ? ' double' : ''}`;
  const boxes = spread.map((i) => pageBox(r, r.pages[i], i, (box) => {
    const image = box.querySelector('img');
    if (image && noteWide(r, image, r.pages[i]?.id) && spread.length > 1 && box.isConnected) r.render();
  }));
  body.replaceChildren(h('div', { class: 'sheet' }, r.mode === 'rtl' ? [...boxes].reverse() : boxes));
  boxes.forEach((b) => b.load());
  setZoom(r, r.zoom);
  body.scrollTo(r.mode === 'rtl' ? body.scrollWidth : 0, 0);
  loadNeighbours(r, spread);

  const drag = { moved: false };
  body.onclick = (e) => {
    if (e.target.closest('button') || drag.moved) return;
    const x = e.clientX / body.clientWidth;
    if (x > 0.35 && x < 0.65) return r.toggleBars();
    turn(r, (x < 0.5) === (r.mode === 'rtl') ? 1 : -1);
  };
  body.onpointerdown = (e) => startDrag(body, drag, e);
  const rtl = r.mode === 'rtl';
  const sheet = body.querySelector('.sheet');
  const noFingers = watchFingers(body, {
    tap(x, y) {
      if (r.panels.close()) return;
      const by = tapAction(x / body.clientWidth, y / body.clientHeight, rtl);
      if (by) turn(r, by);
      else r.toggleBars();
    },
    doubleTap: (x, y) => setZoom(r, r.zoom > 1 ? 1 : 2, { clientX: x, clientY: y }),
    pinch(factor, x, y, dx, dy) {
      setZoom(r, r.zoom * factor, { clientX: x, clientY: y });
      body.scrollBy(-dx, -dy);
    },
    // An enlarged page moves first, and turns once its edge is reached.
    canSwipe: (dx) => (dx < 0 ? body.scrollWidth - body.clientWidth - body.scrollLeft < 2 : body.scrollLeft < 2),
    swipe: (dx) => { sheet.style.translate = `${dx}px 0`; },
    swiped(dx, speed) {
      const by = swipeTurn(dx, speed, body.clientWidth, rtl);
      settle(sheet, dx, by ? Math.sign(dx) * body.clientWidth : 0, () => { if (by && sheet.isConnected) turn(r, by); });
    },
  });
  let scrolled = 0;
  body.onwheel = (e) => {
    if (e.ctrlKey) {
      e.preventDefault();
      return setZoom(r, r.zoom * (e.deltaY < 0 ? 1.15 : 1 / 1.15), e);
    }
    // At the end of what can be scrolled the wheel turns the page.
    const down = e.deltaY > 0;
    const room = down ? body.scrollHeight - body.clientHeight - body.scrollTop > 1 : body.scrollTop > 0;
    if (room) scrolled = e.timeStamp;
    else if (e.timeStamp - scrolled > 300 && Math.abs(e.deltaY) > 20) turn(r, down ? 1 : -1);
  };
  const resize = new ResizeObserver(() => { if (spreadNow(r).length !== spread.length) r.render(); });
  resize.observe(body);
  return {
    step: (delta) => turn(r, delta),
    destroy() {
      noFingers();
      resize.disconnect();
      body.onpointerdown = null;
      body.onwheel = null;
    },
  };
}

/** Asks for the pages around the spread, so turning does not wait for them. */
function loadNeighbours(r, spread) {
  const [first, last] = [spread[0], spread.at(-1)];
  for (const p of [r.pages[last + 1], r.pages[last + 2], r.pages[last + 3], r.pages[first - 1]]) {
    if (!p) continue;
    const image = new Image();
    image.onload = () => noteWide(r, image, p.id);
    if (prefs.get('crop')) image.crossOrigin = 'anonymous';
    image.src = pageUrl(r, p);
  }
  if (r.page >= r.pages.length - 3 && r.index < r.chapters.length - 1) r.loadPages(r.index + 1).catch(() => {});
}

/** Moves an enlarged page with the mouse. `drag.moved` keeps the click that follows from turning it. */
function startDrag(body, drag, e) {
  drag.moved = false;
  const from = { x: e.clientX, y: e.clientY, left: body.scrollLeft, top: body.scrollTop };
  if (e.pointerType !== 'mouse' || e.button !== 0) return;
  const move = (m) => {
    if (!drag.moved && Math.hypot(m.clientX - from.x, m.clientY - from.y) < 6) return;
    drag.moved = true;
    body.scrollTo(from.left - (m.clientX - from.x), from.top - (m.clientY - from.y));
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', () => window.removeEventListener('pointermove', move), { once: true });
}

/** Zooms the sheet, keeping the point under the pointer where it is. */
export function setZoom(r, zoom, pointer) {
  const { body } = r;
  const sheet = body.querySelector('.sheet');
  if (!sheet) return;
  const next = Math.min(Math.max(zoom, 1), MAX_ZOOM);
  const factor = next / r.zoom;
  const [x, y] = pointer ? [pointer.clientX, pointer.clientY] : [body.clientWidth / 2, body.clientHeight / 2];
  const place = [(body.scrollLeft + x) * factor - x, (body.scrollTop + y) * factor - y];
  r.zoom = next;
  sheet.style.zoom = next;
  if (factor !== 1) body.scrollTo(...place);
}

/** Turns to the next (1) or previous (-1) page or chapter. */
export function turn(r, delta) {
  const spread = spreadNow(r);
  const next = delta > 0 ? spread.at(-1) + 1 : spread[0] - 1;
  if (next < 0) return r.goChapter(-1, 'end');
  if (next >= r.pages.length) return r.goChapter(1);
  r.hideBars();
  r.goPage(next);
}
