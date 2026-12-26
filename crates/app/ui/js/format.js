// Texts and choices that need neither the page nor Rust, so tests can run them in Node.

export function chapterName(c) {
  if (c.title) return c.title;
  const number = c.number > 0 ? `Chapter ${c.number}` : 'Unnamed chapter';
  return c.volume > 0 ? `Volume ${c.volume}, ${number.toLowerCase()}` : number;
}

export function timeAgo(ms) {
  if (!ms) return 'never';
  const s = (Date.now() - ms) / 1000;
  const rel = new Intl.RelativeTimeFormat('en', { numeric: 'auto' });
  if (s < 60) return 'just now';
  if (s < 3600) return rel.format(-Math.floor(s / 60), 'minute');
  if (s < 86400) return rel.format(-Math.floor(s / 3600), 'hour');
  if (s < 7 * 86400) return rel.format(-Math.floor(s / 86400), 'day');
  return formatDate(ms);
}

export const formatDate = (ms) => new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });

export const plural = (n, one, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

const names = new Intl.DisplayNames(['en'], { type: 'language' });
export function languageName(locale) {
  if (!locale) return 'Multiple languages';
  try { return names.of(locale.replace('_', '-')); } catch { return locale; }
}

/** `ENUM_NAME` → "Enum name". */
export const sentence = (s) => (s.charAt(0) + s.slice(1).toLowerCase()).replace(/_/g, ' ');

/** Port of `getPreferredBranch`: the branch being read, else the largest. */
export function preferredBranch(chapters, chapterId) {
  const current = chapters.find((c) => c.id === chapterId);
  if (current) return current.branch;
  const count = new Map();
  for (const c of chapters) count.set(c.branch, (count.get(c.branch) || 0) + 1);
  return [...count].reduce((best, x) => (!best || x[1] > best[1] ? x : best), null)?.[0] ?? null;
}

/** `1536` → "2 KB". */
export function bytes(n) {
  const units = ['bytes', 'KB', 'MB', 'GB'];
  let i = 0;
  while (n >= 1000 && i < 3) { n /= 1000; i += 1; }
  return `${n < 10 && i > 1 ? n.toFixed(1) : Math.round(n)} ${units[i]}`;
}

/** Drops the signs of Markdown some websites use in descriptions, and keeps the words. */
export const withoutMarkdown = (text) => text
  .replace(/!\[([^\]\n]*)\]\([^)\s]*\)/g, '$1')
  .replace(/\[([^\]\n]+)\]\((?:https?:|\/)[^)\s]*(?:\s+"[^"]*")?\)/g, '$1')
  .replace(/^ {0,3}#{1,6}\s+/gm, '')
  .replace(/^\s*(?:[-*_]\s*){3,}$/gm, '')
  .replace(/(\*\*\*|\*\*|___|__)(?=\S)([^\n]*?\S)\1/g, '$2')
  .replace(/(^|[\s("“])([*_])(?=\S)([^*_\n]*?\S)\2(?=$|[\s.,;:!?)"”])/gm, '$1$3')
  .replace(/^>\s?/gm, '')
  .replace(/\\([*_#[\]()~>`-])/g, '$1');

/**
 * Where reading goes on: `{ index, page, scroll }`, or null if the chapter is not in the list. After the end of a
 * chapter that is the next one. Kotatsu opens the finished chapter on its last page.
 */
export function placeToContinue(chapters, history) {
  const index = history ? chapters.findIndex((c) => c.id === history.chapterId) : -1;
  if (index < 0) return null;
  // `percent` was computed for the number of chapters there were then, see `readPart` in reader/logic.js.
  const finished = history.chaptersCount > 0 && Math.abs(history.percent * history.chaptersCount - (index + 1)) < 0.001
    // Only the top of a long last page was seen.
    && !(history.scroll > 0 && history.scroll < 0.5);
  if (finished && index + 1 < chapters.length) return { index: index + 1, page: 0, scroll: 0 };
  return { index, page: history.page, scroll: history.scroll };
}

/** What an error of a website means for the user, or null if the error is something else. */
export function siteProblem(message) {
  // Addresses may contain any number or word.
  const s = message.replace(/https?:\/\/\S+/g, '');
  if (/unknown source|no such source|source .* not found/i.test(s)) return 'This source is not available in Rustatsu yet.';
  if (/cloudflare|challenge|captcha|HTTP 403/i.test(s)) return 'The website is blocking apps.';
  if (/too many requests|HTTP 429/i.test(s)) return 'The website asks for a break, because it was read too fast. Try again in a few minutes.';
  if (/(^|: )not found:|HTTP (404|410)/i.test(s)) return 'The website does not have this page any more. It may have been moved or removed.';
  if (/HTTP 5\d\d/i.test(s)) return 'The website has a problem of its own right now. Try again later, or try another source.';
  if (/dns|connect|timed? ?out|error sending request|error decoding response body/i.test(s)) return 'The website did not answer. Check your connection or try another source.';
  if (/invalid JSON|a script of the website failed|the image could not be read/i.test(s)) return 'The website answered with something Rustatsu cannot read. It may have changed.';
  return null;
}
