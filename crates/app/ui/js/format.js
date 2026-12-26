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
