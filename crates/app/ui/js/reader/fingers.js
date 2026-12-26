// Fingers on the page: taps, double taps, pinching and swiping. What they mean is up to the layout.
// Port of `TapGridDispatcher` and of the gestures in `WebtoonScalingFrame`.

/** A second tap within this time belongs to the first. */
const DOUBLE = 230;
/** Fingers never hold perfectly still. */
const SLOP = 10;

/**
 * Watches `body`. `on.tap(x, y)`, `on.doubleTap(x, y)`, `on.pinch(factor, x, y, dx, dy)`, and for swipes
 * `on.canSwipe(dx)`, `on.swipe(dx)` on the way and `on.swiped(dx, speed)` at the end. Returns a function that ends it.
 */
export function watchFingers(body, on) {
  let start = null;
  let pinch = null;
  let sideways = false;
  let moved = false;
  let waiting = null; // The tap that may still become a double tap.

  const between = ([a, b]) => ({ x: (a.clientX + b.clientX) / 2, y: (a.clientY + b.clientY) / 2, gap: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) || 1 });
  const forget = () => { clearTimeout(waiting?.timer); waiting = null; };

  function touchstart(e) {
    if (e.touches.length === 2) {
      // Otherwise the webview scrolls with two fingers.
      if (e.cancelable) e.preventDefault();
      if (sideways) on.swiped(0, 0);
      sideways = false;
      start = null;
      forget();
      pinch = between(e.touches);
      return;
    }
    if (e.touches.length !== 1) return;
    const { clientX: x, clientY: y } = e.touches[0];
    moved = false;
    sideways = false;
    start = e.target.closest?.('button, a, input, select, summary') ? null : { x, y, at: e.timeStamp, dx: 0 };
  }

  function touchmove(e) {
    if (pinch) {
      if (e.touches.length !== 2) return;
      if (e.cancelable) e.preventDefault();
      const now = between(e.touches);
      on.pinch(now.gap / pinch.gap, now.x, now.y, now.x - pinch.x, now.y - pinch.y);
      pinch = now;
      return;
    }
    if (!start) return;
    const [dx, dy] = [e.touches[0].clientX - start.x, e.touches[0].clientY - start.y];
    if (!moved) {
      if (Math.hypot(dx, dy) < SLOP) return;
      moved = true;
      sideways = Math.abs(dx) > Math.abs(dy) * 1.2 && !!on.canSwipe?.(dx);
    }
    if (!sideways) return;
    if (e.cancelable) e.preventDefault();
    start.dx = dx;
    on.swipe(dx);
  }

  function touchend(e) {
    if (pinch) {
      // The finger that is lifted last does not count as a tap.
      if (!e.touches.length) pinch = null;
      return;
    }
    if (!start) return;
    const { x, y, at, dx } = start;
    start = null;
    if (sideways) {
      sideways = false;
      on.swiped(dx, dx / Math.max(e.timeStamp - at, 1));
      return;
    }
    if (moved || e.timeStamp - at > 500) return;
    // No click follows, which would count as a tap once more.
    if (e.cancelable) e.preventDefault();
    if (waiting && Math.hypot(waiting.x - x, waiting.y - y) < 60) {
      forget();
      on.doubleTap(x, y);
      return;
    }
    forget();
    waiting = { x, y, timer: setTimeout(() => { waiting = null; on.tap(x, y); }, DOUBLE) };
  }

  function touchcancel() {
    if (sideways) on.swiped(0, 0);
    start = null;
    pinch = null;
    sideways = false;
  }

  const events = { touchstart, touchmove, touchend, touchcancel };
  for (const [name, fn] of Object.entries(events)) body.addEventListener(name, fn, { passive: false });
  return () => {
    forget();
    for (const [name, fn] of Object.entries(events)) body.removeEventListener(name, fn);
  };
}
