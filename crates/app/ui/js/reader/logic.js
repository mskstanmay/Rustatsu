// Decisions of the reader that need neither the page nor Rust, so tests can run them in Node.

/** Backgrounds of the reader, with the colours of text written straight on them. */
export const PAPERS = {
  black: { label: 'Black', paper: '#000000', text: '#edf1ee', muted: '#a3b5ba' },
  dark: { label: 'Dark grey', paper: '#1b1b1b', text: '#edf1ee', muted: '#a3b5ba' },
  gray: { label: 'Grey', paper: '#6b6b6b', text: '#ffffff', muted: '#ffffff' },
  light: { label: 'Light grey', paper: '#e8e8e8', text: '#18303c', muted: '#4a606b' },
  white: { label: 'White', paper: '#ffffff', text: '#18303c', muted: '#4a606b' },
};

/** Layouts by the id Kotatsu's `ReaderMode` gives them. */
const MODES = { 1: 'ltr', 2: 'webtoon', 3: 'rtl' };
export const modeOf = (id) => MODES[id] ?? null;
export const modeId = (mode) => Number(Object.keys(MODES).find((id) => MODES[id] === mode)) || null;

const LONG_STRIP_TAGS = /webtoon|manhwa|manhua|long strip|full colou?r/i;
export const hasStripTag = (manga) => (manga.tags || []).some((t) => LONG_STRIP_TAGS.test(t.title));
/** Port of `DetectReaderModeUseCase`: pages this much taller than wide are slices of a strip. */
export const isLong = (width, height) => width * 1.8 < height;

export const PLAIN = { brightness: 0, contrast: 0, invert: false, grayscale: false, book: false };
export const isPlain = (c) => Object.entries(PLAIN).every(([key, none]) => (c[key] || none) === none);
/** CSS filter for page colours. Port of `ReaderColorFilter`; the order of the steps matters. */
export const colourFilter = (c) => [
  c.grayscale && 'grayscale(1)', c.invert && 'invert(1)', c.brightness && `brightness(${1 + c.brightness})`,
  c.contrast && `contrast(${1 + c.contrast})`, c.book && 'url(#book-paper)',
].filter(Boolean).join(' ') || 'none';

/**
 * What a tap at `x`, `y` (parts of the width and height) does: -1 the page before, 1 the next one, 0 the bars.
 * Kotatsu's defaults of `TapGridSettings`, where the outer fields are half as wide as the middle ones. Deviation:
 * left and right follow the reading direction, as with the mouse; Kotatsu's right side is always the next page.
 */
export function tapAction(x, y, rtl = false) {
  const [column, row] = [Math.round(x * 2), Math.round(y * 2)];
  if (column === 1) return row - 1;
  return (column === 0) === rtl ? 1 : -1;
}

/** Whether a swipe by `dx` turns the page: far enough, or quick. 1 is the next page, -1 the one before, 0 neither. */
export function swipeTurn(dx, speed, width, rtl = false) {
  const enough = Math.abs(dx) > width * 0.25 || (Math.abs(dx) > 24 && Math.abs(speed) > 0.4);
  if (!enough) return 0;
  return (dx < 0) === rtl ? -1 : 1;
}

/** Port of `computePercent`: how much of the title is read after `page` of chapter `index`. */
export const readPart = (index, page, pages, chapters) => (index + (page + 1) / pages) / chapters;

/**
 * Pages shown together with page `at`, in reading order. `setting` is off, pairs or cover (the
 * first page alone); `wide` has the ids of pages that are a spread of their own.
 */
export function spreadOf(pages, at, { setting, landscape, wide }) {
  if (setting === 'off' || !setting || !landscape) return [at];
  const alone = (i) => !pages[i] || wide.has(pages[i].id) || (setting === 'cover' && i === 0);
  for (let i = 0; ; ) {
    const spread = alone(i) || alone(i + 1) ? [i] : [i, i + 1];
    if (spread.includes(at)) return spread;
    i += spread.length;
  }
}

/**
 * Empty borders of a page (RGBA pixels): the rows and columns that look like the corners, as
 * parts of its size from the top, right, bottom and left. Null when there is nothing to cut.
 */
export function emptyBorders(data, w, height) {
  const light = (x, y) => { const i = (y * w + x) * 4; return (data[i] + data[i + 1] * 2 + data[i + 2]) / 4; };
  const paper = light(1, 1);
  // Only white and black borders; anything else belongs to the picture.
  if (paper > 40 && paper < 215) return null;
  const blank = (count, at) => {
    let ink = 0;
    for (let i = 0; i < count; i++) if (Math.abs(at(i) - paper) > 40) ink += 1;
    return ink <= count * 0.005;
  };
  const edge = (size, count, at) => {
    let n = 0;
    while (n < size * 0.4 && blank(count, (i) => at(n, i))) n += 1;
    // An almost empty page stays as it is.
    return n >= size * 0.4 ? 0 : Math.max(0, n - 2) / size;
  };
  const sides = [
    edge(height, w, (n, i) => light(i, n)), edge(w, height, (n, i) => light(w - 1 - n, i)),
    edge(height, w, (n, i) => light(i, height - 1 - n)), edge(w, height, (n, i) => light(n, i)),
  ];
  return sides.some((x) => x > 0.01) ? sides : null;
}
