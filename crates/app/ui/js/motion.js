// Movement that answers what the user does. Nothing here changes data, and everything still works
// without it: whoever asked their system for less motion sees the results at once.

const calm = matchMedia('(prefers-reduced-motion: reduce)');
export const still = () => calm.matches;

const GLIDE = 'cubic-bezier(.2, .8, .2, 1)';
/** Goes a little too far and comes back. */
const SPRING = 'cubic-bezier(.3, 1.45, .5, 1)';

const play = (el, frames, options) => (still() ? null : el.animate(frames, options));

// ---------- switches ----------

/** Squashes the knob of a switch while it moves to the other side. */
export function watchSwitches() {
  document.addEventListener('change', (e) => {
    if (!e.target.matches(':is(.field, .toolbar, .rpanel) input[type=checkbox]')) return;
    play(e.target, [{ scale: '1 1' }, { scale: '1.4 .68', offset: 0.35 }, { scale: '.88 1.12', offset: 0.7 }, { scale: '1 1' }],
      { duration: 380, easing: 'ease-out', pseudoElement: '::before' });
  });
}

// ---------- tabs ----------

/** Moves the mark of the current entry (its `::before`) from the place `from` to where it belongs. */
export function glide(el, from) {
  const to = el.getBoundingClientRect();
  if (!to.width || !from?.width || (from.left === to.left && from.top === to.top)) return;
  play(el, [
    { translate: `${from.left - to.left}px ${from.top - to.top}px`, scale: `${from.width / to.width} ${from.height / to.height}` },
    { translate: '0 0', scale: '1 1' }], { duration: 340, easing: GLIDE, pseudoElement: '::before' });
}

/** Every page builds its tabs anew. When they are the same ones, the line glides to the new tab. */
export function watchTabs(main) {
  let last = null;
  const arrived = (tabs) => {
    const links = [...tabs.querySelectorAll(':scope > a')];
    const current = links.find((a) => a.hasAttribute('aria-current'));
    if (!current) return;
    const [box, at] = [tabs.getBoundingClientRect(), current.getBoundingClientRect()];
    const now = { key: links.map((a) => a.getAttribute('href')).join(' '), left: at.left - box.left, top: at.top - box.top, width: at.width, height: at.height };
    if (last?.key === now.key) glide(current, new DOMRect(last.left + box.left, last.top + box.top, last.width, last.height));
    last = now;
  };
  new MutationObserver((records) => {
    for (const { addedNodes } of records) for (const node of addedNodes) if (node.matches?.('.tabs')) arrived(node);
  }).observe(main, { childList: true, subtree: true });
}

// ---------- menus ----------

/** The menu starts as its button and unfolds from there. */
export function unfold(menu, trigger) {
  if (still()) return;
  const [b, m] = [trigger.getBoundingClientRect(), menu.getBoundingClientRect()];
  const [left, right, bottom] = [Math.max(0, b.left - m.left), Math.max(0, m.right - b.right), Math.max(0, m.height - b.height)];
  menu.closed = [{ translate: `0 ${b.top - m.top}px`, clipPath: `inset(0 ${right}px ${bottom}px ${left}px round 6px)` },
    // Beyond the edges, so the shadow is not cut off.
    { translate: '0 0', clipPath: 'inset(-40px -40px -40px -40px round 8px)' }];
  play(menu, menu.closed, { duration: 280, easing: GLIDE });
  [...menu.children].forEach((item, i) => play(item, [{ opacity: 0, translate: '0 -6px' }, { opacity: 1, translate: '0 0' }],
    { duration: 180, delay: 60 + Math.min(i, 8) * 24, easing: 'ease-out', fill: 'backwards' }));
}

/** Folds a menu back into its button and takes it away. */
export function fold(menu) {
  menu.inert = true;
  const folding = menu.closed && play(menu, [...menu.closed].reverse(), { duration: 140, easing: 'ease-in', fill: 'forwards' });
  if (folding) folding.finished.then(() => menu.remove(), () => menu.remove());
  else menu.remove();
}

// ---------- hold ----------

const HOLD = 800;

/** Calls `done` when `el` is kept pressed long enough, `short` when it is let go before. */
export function onHold(el, done, short) {
  let timer = null;
  const stop = () => {
    clearTimeout(timer);
    timer = null;
    el.classList.remove('holding');
  };
  el.addEventListener('pointerdown', (e) => {
    if (e.button || el.disabled) return;
    el.classList.add('holding');
    timer = setTimeout(() => {
      stop();
      play(el, [{ scale: 1 }, { scale: 1.12 }, { scale: 1 }], { duration: 260, easing: SPRING });
      done();
    }, HOLD);
  });
  el.addEventListener('pointerup', () => {
    if (!timer) return;
    stop();
    play(el, [{ translate: '0' }, { translate: '-4px' }, { translate: '3px' }, { translate: '0' }], { duration: 220 });
    short();
  });
  for (const gone of ['pointerleave', 'pointercancel']) el.addEventListener(gone, stop);
  // A long press on a touch screen would open the menu of the browser.
  el.addEventListener('contextmenu', (e) => timer && e.preventDefault());
}

// ---------- progress ----------

/** Turns a button into a progress bar while something runs. Returns `{ set(0…1), end() }`. */
export function progressButton(el) {
  let working = false;
  let width = '';
  return {
    set(part) {
      if (!working) {
        working = true;
        width = `${el.offsetWidth}px`;
        el.style.width = width;
        el.offsetWidth; // Without a width to start from, the change would be a jump.
        el.classList.add('working');
        el.style.width = '';
        el.setAttribute('role', 'progressbar');
      }
      el.style.setProperty('--part', part);
      el.setAttribute('aria-valuenow', Math.round(part * 100));
    },
    end() {
      if (!working) return;
      working = false;
      el.classList.remove('working');
      el.removeAttribute('role');
      el.removeAttribute('aria-valuenow');
      el.style.width = width;
      setTimeout(() => { if (!working) el.style.width = ''; }, 400);
    },
  };
}

// ---------- the heart ----------

let hearts = 0;
const HEART = 'M12 20.2C7.500 16.800 4 13.800 4 9.900A4.300 4.300 0 0 1 12 7.600a4.300 4.300 0 0 1 8 2.300c0 3.900-3.500 6.900-8 10.300z';

/** A heart that is full once the title is in the library. `pour` fills or empties it before the user's eyes. */
export function heart() {
  const make = (tag, attrs, ...children) => {
    const el = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, v);
    el.append(...children);
    return el;
  };
  const id = `heart-${hearts += 1}`;
  return make('svg', { viewBox: '0 0 24 24', class: 'icon heart', 'aria-hidden': 'true' },
    make('clipPath', { id }, make('path', { d: HEART })),
    // One wave is 24 wide, like the heart's box, so it can move on by that much and look the same.
    make('g', { 'clip-path': `url(#${id})` }, make('path', { class: 'liquid', d: 'M-48 0q6-3.200 12 0t12 0 12 0 12 0 12 0 12 0V26H-48z' })),
    make('path', { d: HEART }));
}

export function pour(svg, full) {
  const liquid = svg.querySelector('.liquid');
  if (full) {
    play(liquid, [{ translate: '0 21px' }, { translate: '20px 12px', offset: 0.45 }, { translate: '36px 6px', offset: 0.75 }, { translate: '48px 2px' }],
      { duration: 1150, easing: 'ease-out' });
    play(svg, [{ scale: '1 1' }, { scale: '1.14 .9', offset: 0.3 }, { scale: '.94 1.1', offset: 0.6 }, { scale: '1 1' }], { duration: 520, delay: 720, easing: 'ease-out' });
  } else play(liquid, [{ translate: '48px 2px' }, { translate: '24px 21px' }], { duration: 520, easing: 'ease-in' });
}

// ---------- drag ----------

/**
 * Lets the mouse pick up `item` by `handle`. A copy follows the pointer and leans into the movement.
 * `onmove(x, y)` is called on the way; `ondrop(x, y)` returns true when the item was taken there, otherwise it
 * goes back to its place. Escape lets go of it. `onend(taken)` follows in both cases; `when` can forbid it.
 */
export function tiltDrag(handle, item, { when, onstart, onmove, ondrop, onend }) {
  handle.addEventListener('dragstart', (e) => e.preventDefault());
  // A grip is only for dragging; without this the mouse also selects text on its way.
  if (handle !== item) handle.addEventListener('mousedown', (e) => e.preventDefault());
  handle.addEventListener('pointerdown', (down) => {
    // On a touch screen a cover is where one scrolls; a handle has `touch-action: none`.
    if (down.button || (down.pointerType === 'touch' && handle === item) || when?.() === false) return;
    let ghost = null;
    let frame = 0;
    let lean = 0;
    let hang = 0; // How far a cover has slid down to hang below the pointer, where it hides nothing.
    let hangs = 0;
    const at = { x: down.clientX, y: down.clientY };
    const last = { ...at };
    const draw = () => {
      // The faster it moves, the more it leans; at rest it hangs straight.
      const aim = Math.max(-16, Math.min(16, (at.x - last.x) * 1.1));
      lean += (aim - lean) * 0.16;
      last.x += (at.x - last.x) * 0.5;
      last.y += (at.y - last.y) * 0.5;
      hang += (hangs - hang) * 0.25;
      ghost.style.translate = `${at.x - down.clientX}px ${at.y - down.clientY + hang}px`;
      ghost.style.rotate = still() ? '' : `${lean.toFixed(2)}deg`;
      frame = requestAnimationFrame(draw);
    };
    const lift = () => {
      const box = item.getBoundingClientRect();
      ghost = item.cloneNode(true);
      ghost.classList.add('dragged');
      ghost.inert = true;
      Object.assign(ghost.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px`,
        transformOrigin: `${down.clientX - box.left}px ${handle === item ? 0 : down.clientY - box.top}px` });
      if (handle === item) hangs = down.clientY - box.top + 18;
      (item.closest('dialog') || document.body).append(ghost);
      item.classList.add('lifted');
      document.documentElement.classList.add('dragging');
      onstart?.();
      draw();
    };
    const move = (e) => {
      at.x = e.clientX;
      at.y = e.clientY;
      if (!ghost && Math.hypot(at.x - down.clientX, at.y - down.clientY) < 7) return;
      if (!ghost) lift();
      e.preventDefault();
      onmove?.(at.x, at.y);
    };
    const end = (taken) => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', drop);
      window.removeEventListener('pointercancel', cancel);
      window.removeEventListener('keydown', key, true);
      if (!ghost) return;
      cancelAnimationFrame(frame);
      document.documentElement.classList.remove('dragging');
      onend?.(!!taken);
      const [here, home] = [ghost.getBoundingClientRect(), item.getBoundingClientRect()];
      const done = () => { ghost.remove(); item.classList.remove('lifted'); };
      const landing = play(ghost, taken && handle === item
        ? [{ opacity: 1, scale: 1 }, { opacity: 0, scale: 0.2 }]
        : [{}, { translate: `${home.left - here.left + parseFloat(ghost.style.translate)}px ${home.top - here.top + parseFloat(ghost.style.translate.split(' ')[1] || 0)}px`, rotate: '0deg' }],
      { duration: 240, easing: GLIDE, fill: 'forwards' });
      if (landing) landing.finished.then(done, done);
      else done();
    };
    const drop = (e) => {
      if (ghost) {
        // The click that follows belongs to the drag.
        const swallow = (click) => { click.preventDefault(); click.stopPropagation(); };
        window.addEventListener('click', swallow, { capture: true, once: true });
        setTimeout(() => window.removeEventListener('click', swallow, true), 0);
      }
      end(ghost && ondrop(e.clientX, e.clientY));
    };
    const cancel = () => end(false);
    const key = (e) => {
      if (e.key !== 'Escape' || !ghost) return;
      e.preventDefault();
      e.stopPropagation();
      cancel();
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', drop);
    window.addEventListener('pointercancel', cancel);
    window.addEventListener('keydown', key, true);
  });
}

/** Runs `change`, which moves rows around, and lets them slide to their new places. */
export function slide(rows, change) {
  const before = new Map(rows.map((el) => [el, el.getBoundingClientRect().top]));
  change();
  for (const [el, top] of before) {
    const by = top - el.getBoundingClientRect().top;
    if (by) play(el, [{ translate: `0 ${by}px` }, { translate: '0 0' }], { duration: 220, easing: GLIDE });
  }
}

// ---------- swipe ----------

/** Lets go of `el`, which a finger moved sideways by `from`: it goes on to `to`, then `done` runs. */
export function settle(el, from, to, done) {
  el.style.translate = '';
  const way = play(el, [{ translate: `${from}px 0` }, { translate: `${to}px 0` }], { duration: to ? 130 : 260, easing: to ? 'ease-out' : GLIDE });
  if (way) way.finished.then(done, () => {});
  else done();
}

// ---------- pull ----------

/** How far the page follows a pull of `raw` pixels: less and less, like rubber. */
export const stretch = (raw) => 120 * (1 - Math.exp(-Math.max(0, raw) / 280));
/** A pull this long does something. */
export const ENOUGH = 340;

/**
 * Pulling further at the top of `scroller` stretches `content`. `label(enough)` is the text above it; letting go
 * after a long pull calls `onpull`. `area` is where the wheel and the fingers count. Returns a function that ends it.
 */
export function elasticPull(scroller, content, { label, onpull, area = content }) {
  let raw = 0;
  let idle = 0;
  let lastWheel = 0;
  let touch = null;
  let hint = null;
  const draw = () => {
    if (!hint) {
      hint = document.createElement('p');
      hint.className = 'pull';
      hint.setAttribute('aria-hidden', 'true');
      scroller.prepend(hint);
    }
    // What is pushed down would otherwise count as more to scroll to.
    scroller.classList.add('pulled');
    const by = stretch(raw);
    const text = label(raw >= ENOUGH);
    if (hint.textContent !== text) hint.textContent = text;
    hint.classList.toggle('enough', raw >= ENOUGH);
    hint.style.setProperty('--by', `${by}px`);
    content.style.translate = `0 ${by}px`;
  };
  const release = () => {
    clearTimeout(idle);
    if (!raw) return;
    const [by, enough] = [stretch(raw), raw >= ENOUGH];
    raw = 0;
    content.style.translate = '';
    hint?.remove();
    hint = null;
    const back = play(content, [{ translate: `0 ${by}px` }, { translate: '0 0' }], { duration: 460, easing: SPRING });
    const settled = () => raw || scroller.classList.remove('pulled');
    if (back) back.finished.then(settled, settled);
    else settled();
    if (enough) onpull();
  };
  const pull = (by) => {
    raw = Math.max(0, raw + by);
    if (raw) draw();
    else release();
  };
  const wheel = (e) => {
    const fresh = e.timeStamp - lastWheel > 200;
    lastWheel = e.timeStamp;
    if (still() || e.ctrlKey || scroller.scrollTop > 0 || !content.isConnected) return;
    const by = -e.deltaY * (e.deltaMode ? 32 : 1);
    // Only a movement that begins at the top: scrolling up fast does not end in a pull.
    if (!raw && (by <= 0 || !fresh)) return;
    pull(by);
    clearTimeout(idle);
    idle = setTimeout(release, 260);
  };
  const touchstart = (e) => { touch = scroller.scrollTop <= 0 && e.touches.length === 1 ? e.touches[0].clientY : null; };
  const touchmove = (e) => {
    if (still() || touch == null) return;
    if (e.touches.length > 1) {
      // A second finger: this is no pull but a zoom.
      touch = null;
      release();
      return;
    }
    const y = e.touches[0].clientY;
    pull((y - touch) * 1.6);
    touch = y;
  };
  const events = { wheel, touchstart, touchmove, touchend: release, touchcancel: release };
  for (const [name, fn] of Object.entries(events)) area.addEventListener(name, fn, { passive: true });
  return () => {
    clearTimeout(idle);
    hint?.remove();
    scroller.classList.remove('pulled');
    for (const [name, fn] of Object.entries(events)) area.removeEventListener(name, fn);
  };
}
