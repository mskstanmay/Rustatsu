// Run with: node --test "crates/app/ui-tests/*.test.mjs"
import assert from 'node:assert/strict';
import test from 'node:test';
import {
  PLAIN, colourFilter, emptyBorders, hasStripTag, isLong, isPlain, modeId, modeOf, readPart, spreadOf, swipeTurn, tapAction,
} from '../ui/js/reader/logic.js';

const pages = (n) => Array.from({ length: n }, (_, i) => ({ id: String(i) }));
const spreads = (n, options) => {
  const all = [];
  for (let at = 0; at < n; at += all.at(-1).length) all.push(spreadOf(pages(n), at, { landscape: true, wide: new Set(), ...options }));
  return all;
};

test('pages are paired only in wide windows', () => {
  assert.deepEqual(spreads(5, { setting: 'pairs' }), [[0, 1], [2, 3], [4]]);
  assert.deepEqual(spreads(5, { setting: 'cover' }), [[0], [1, 2], [3, 4]]);
  assert.deepEqual(spreads(3, { setting: 'off' }), [[0], [1], [2]]);
  assert.deepEqual(spreads(3, { setting: 'pairs', landscape: false }), [[0], [1], [2]]);
});

test('a wide page stands alone and the pairs start again after it', () => {
  assert.deepEqual(spreads(6, { setting: 'pairs', wide: new Set(['2']) }), [[0, 1], [2], [3, 4], [5]]);
  assert.deepEqual(spreadOf(pages(4), 3, { setting: 'pairs', landscape: true, wide: new Set() }), [2, 3]);
});

test('layouts keep the ids of Kotatsu', () => {
  assert.deepEqual(['ltr', 'webtoon', 'rtl'].map(modeId), [1, 2, 3]);
  assert.deepEqual([1, 2, 3, 4, null, undefined].map(modeOf), ['ltr', 'webtoon', 'rtl', null, null, null]);
  assert.equal(modeId('nonsense'), null);
});

test('strips are recognised by tag and shape', () => {
  assert.ok(hasStripTag({ tags: [{ title: 'Action' }, { title: 'Full Color' }] }));
  assert.ok(!hasStripTag({ tags: [{ title: 'Action' }] }) && !hasStripTag({}));
  assert.ok(isLong(800, 1500) && !isLong(800, 1200));
});

test('progress counts the pages of the current chapter', () => {
  assert.equal(readPart(0, 9, 10, 1), 1);
  assert.equal(readPart(1, 4, 10, 2), 0.75);
});

test('colours become a filter in a fixed order', () => {
  assert.equal(colourFilter(PLAIN), 'none');
  assert.equal(colourFilter({ contrast: 0.5, invert: true, grayscale: true, book: true }), 'grayscale(1) invert(1) contrast(1.5) url(#book-paper)');
  assert.ok(isPlain({}) && isPlain({ title: 'x', brightness: 0 }) && !isPlain({ invert: true }));
});

/** A page of one shade with a rectangle of another in it. */
function picture(w, h, paper, ink, [x0, y0, x1, y1]) {
  const data = new Uint8ClampedArray(w * h * 4).fill(255);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) data.fill(x >= x0 && x < x1 && y >= y0 && y < y1 ? ink : paper, (y * w + x) * 4, (y * w + x) * 4 + 3);
  }
  return data;
}

test('empty borders are cut, with a little left over', () => {
  const [top, right, bottom, left] = emptyBorders(picture(100, 200, 255, 0, [10, 40, 80, 180]), 100, 200);
  assert.deepEqual([top, right, bottom, left].map((x) => Math.round(x * 100)), [19, 18, 9, 8]);
});

test('nothing is cut from grey, full or empty pages', () => {
  assert.equal(emptyBorders(picture(100, 100, 128, 0, [20, 20, 80, 80]), 100, 100), null);
  assert.equal(emptyBorders(picture(100, 100, 255, 0, [0, 0, 100, 100]), 100, 100), null);
  assert.equal(emptyBorders(picture(100, 100, 255, 0, [0, 0, 0, 0]), 100, 100), null);
});

test('taps follow the fields of Kotatsu', () => {
  assert.equal(tapAction(0.5, 0.5), 0);
  assert.deepEqual([tapAction(0.1, 0.5), tapAction(0.9, 0.5)], [-1, 1]);
  assert.deepEqual([tapAction(0.5, 0.1), tapAction(0.5, 0.9)], [-1, 1]);
  // Right to left: the sides change places, top and bottom do not.
  assert.deepEqual([tapAction(0.1, 0.1, true), tapAction(0.9, 0.9, true)], [1, -1]);
  assert.deepEqual([tapAction(0.5, 0.1, true), tapAction(0.5, 0.9, true)], [-1, 1]);
});

test('a swipe turns the page when it is long or quick', () => {
  assert.equal(swipeTurn(-150, -0.1, 400), 1);
  assert.equal(swipeTurn(150, 0.1, 400), -1);
  assert.equal(swipeTurn(-150, -0.1, 400, true), -1);
  assert.equal(swipeTurn(-40, -0.9, 400), 1);
  assert.equal(swipeTurn(-40, -0.1, 400), 0);
  assert.equal(swipeTurn(0, 0, 400), 0);
});
