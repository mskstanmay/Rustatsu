// Comparing what the user typed with titles, forgiving typing mistakes. No DOM, so tests can run it in Node.

const APOSTROPHES = /['’‘`´]/g;

/** Lower case words without accents and punctuation: "Reader’s" → "readers". */
export const plain = (text) => text.toLowerCase().normalize('NFKD').replace(/\p{M}/gu, '').replace(APOSTROPHES, '')
  .replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
const wordsOf = (text) => plain(text).split(' ').filter(Boolean);

/** Letters to add, drop, replace or swap to get from `a` to `b`. */
export function typos(a, b) {
  let before = [];
  let last = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const row = [i];
    for (let j = 1; j <= b.length; j++) {
      const same = a[i - 1] === b[j - 1];
      row[j] = Math.min(row[j - 1] + 1, last[j] + 1, last[j - 1] + (same ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) row[j] = Math.min(row[j], before[j - 2] + 1);
    }
    [before, last] = [last, row];
  }
  return last[b.length];
}

/** Words this alike are the same word, only cut short or in another form: "read" and "reader". */
const SAME = 0.9;

/** How well a typed word fits a word of a title, 0 to 1. */
function fit(typed, word) {
  if (typed === word) return 1;
  if (typed.length >= 3 && word.startsWith(typed)) return 0.95;
  if (word.length >= 4 && typed.startsWith(word) && word.length >= typed.length * 0.7) return SAME;
  if (Math.min(typed.length, word.length) < 4) return 0;
  const alike = 1 - typos(typed, word) / Math.max(typed.length, word.length);
  return alike >= 0.7 ? alike * 0.95 : 0;
}

/** Part of the letters of `words` found again in `others`. */
function covered(words, others) {
  const letters = words.reduce((n, w) => n + w.length, 0);
  return letters ? words.reduce((n, w) => n + w.length * Math.max(0, ...others.map((o) => fit(w, o))), 0) / letters : 0;
}

/**
 * How well a title answers a search: 0 for not at all, 2 for the very title. From 1 up the typed text is in the
 * title as it stands; below, words are missing or spelled differently.
 */
export function rank(query, title) {
  const [q, t] = [plain(query), plain(title)];
  if (!q || !t) return 0;
  if (q === t) return 2;
  const [typed, words] = [wordsOf(query), wordsOf(title)];
  const extra = 0.4 * (1 - covered(words, typed));
  if (` ${t}`.includes(` ${q}`)) return 1.9 - extra;
  // Scripts without spaces, and words cut in the middle.
  if (t.includes(q)) return 1.4 - extra;
  const found = covered(typed, words);
  if (found >= 0.75) return found - extra / 2;
  // A long title that this source knows under a shorter name.
  return t.length > 3 && t.length >= q.length * 0.5 && covered(words, typed) >= SAME ? 0.5 : 0;
}

/** The best rank among the names of a title. */
export const rankTitle = (query, manga) => Math.max(rank(query, manga.title || ''), ...(manga.altTitles || []).map((t) => rank(query, t) * 0.98));

/** Whether every typed word is in the title, so nothing was misspelled. */
function spelled(query, title) {
  const words = wordsOf(title);
  return plain(title).includes(plain(query)) || wordsOf(query).every((w) => words.some((o) => fit(w, o) >= SAME));
}

/**
 * The search the user probably meant, made of words of the title that fits best. Null if one of the titles is
 * spelled as typed, or none is close.
 */
export function didYouMean(query, titles) {
  let best = null;
  for (const title of titles) {
    if (spelled(query, title)) return null;
    const value = covered(wordsOf(query), wordsOf(title));
    if (value >= 0.75 && value > (best?.value || 0)) best = { value, title };
  }
  if (!best) return null;
  // The words as the title writes them, in the order they were typed.
  const words = best.title.split(/\s+/).map((w) => w.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '')).filter((w) => plain(w));
  const meant = wordsOf(query).map((typed) => {
    const [word, value] = words.map((w) => [w, fit(typed, plain(w))]).reduce((a, b) => (b[1] > a[1] ? b : a), ['', 0]);
    // Websites write "Reader's" with different apostrophes; without the ending all of them match.
    return value ? word.replace(/['’‘`´]s?$/iu, '') : null;
  }).filter(Boolean);
  const text = [...new Set(meant)].join(' ');
  return plain(text) === plain(query) ? null : text;
}

/** The beginnings of the longest words. Websites look for parts of words, so a mistake further back does no harm. */
export const beginnings = (query) => [...wordsOf(query)].sort((a, b) => b.length - a.length).filter((w) => w.length >= 5).slice(0, 2)
  .map((w) => w.slice(0, Math.max(4, Math.floor(w.length * 0.6))));

/** The search up to an apostrophe, which websites write in different ways. Null if there is none, or too little is left. */
export function beforeApostrophe(query) {
  const start = query.split(APOSTROPHES)[0].trim();
  return start !== query.trim() && start.length >= 5 ? start : null;
}
