import assert from 'node:assert/strict';
import test from 'node:test';
import {
  bytes, chapterName, languageName, placeToContinue, plural, preferredBranch, sentence, siteProblem, timeAgo, withoutMarkdown,
} from '../ui/js/format.js';

test('chapter names', () => {
  assert.equal(chapterName({ title: 'Prologue', number: 1 }), 'Prologue');
  assert.equal(chapterName({ number: 12.5, volume: 0 }), 'Chapter 12.5');
  assert.equal(chapterName({ number: 3, volume: 2 }), 'Volume 2, chapter 3');
  assert.equal(chapterName({ number: 0, volume: 0 }), 'Unnamed chapter');
});

test('the translation being read wins over the largest', () => {
  const chapters = [{ id: '1', branch: 'a' }, { id: '2', branch: 'b' }, { id: '3', branch: 'b' }];
  assert.equal(preferredBranch(chapters, '1'), 'a');
  assert.equal(preferredBranch(chapters, undefined), 'b');
  assert.equal(preferredBranch([], '1'), null);
});

test('texts', () => {
  assert.equal(plural(1, 'title'), '1 title');
  assert.equal(plural(2, 'entry', 'entries'), '2 entries');
  assert.equal(sentence('POPULARITY_ASC'), 'Popularity asc');
  assert.equal(languageName('pt_BR'), 'Brazilian Portuguese');
  assert.equal(languageName(''), 'Multiple languages');
  assert.deepEqual([500, 1536, 2_500_000, 25_000_000].map(bytes), ['500 bytes', '2 KB', '2.5 MB', '25 MB']);
  assert.equal(timeAgo(0), 'never');
  assert.equal(timeAgo(Date.now() - 3 * 3600 * 1000), '3 hours ago');
});

test('Markdown in descriptions becomes plain words', () => {
  const text = '## Story\n**Kim Dokja** reads *a lot*. See [the novel](https://a.test/x_y_z) and ![cover](https://a.test/c.png).\n---\n> quoted\n5\\* of 5';
  assert.equal(withoutMarkdown(text), 'Story\nKim Dokja reads a lot. See the novel and cover.\n\nquoted\n5* of 5');
  for (const same of ['2 * 3 * 4 = 24', 'snake_case_name', '[Spoiler] (no link)', 'a ** b', '- one\n- two', '**', 'Rated 5*']) assert.equal(withoutMarkdown(same), same);
});

test('reading goes on where it stopped, or in the next chapter', () => {
  const chapters = ['a', 'b', 'c'].map((id) => ({ id }));
  const history = { chapterId: 'b', page: 4, scroll: 0, percent: (1 + 5 / 10) / 3, chaptersCount: 3 };
  assert.deepEqual(placeToContinue(chapters, history), { index: 1, page: 4, scroll: 0 });
  // Rust keeps the percentage in single precision.
  const finished = { ...history, page: 9, percent: Math.fround(2 / 3) };
  assert.deepEqual(placeToContinue(chapters, finished), { index: 2, page: 0, scroll: 0 });
  assert.equal(placeToContinue(chapters, { ...finished, scroll: 0.2 }).index, 1, 'the last long page was only begun');
  // Everything was read, and later a chapter came out.
  const all = { ...finished, percent: 1, chaptersCount: 2 };
  assert.equal(placeToContinue(chapters, all).index, 2);
  assert.equal(placeToContinue(chapters.slice(0, 2), all).index, 1, 'no new chapter');
  assert.equal(placeToContinue(chapters, { ...history, percent: -1, chaptersCount: 0 }).index, 1, 'unknown progress');
  assert.equal(placeToContinue(chapters, { ...history, chapterId: 'x' }), null);
  assert.equal(placeToContinue(chapters, null), null);
});

test('errors of websites are explained, others are left alone', () => {
  assert.match(siteProblem('request failed: error sending request for url (https://a.test/)'), /did not answer/);
  assert.match(siteProblem('page 1: request failed: error decoding response body for url (https://a.test/1.png)'), /did not answer/);
  assert.match(siteProblem('HTTP 503 Service Unavailable at https://a.test/'), /problem of its own/);
  assert.match(siteProblem('not found: https://a.test/500/connect'), /not have this page/);
  assert.match(siteProblem('HTTP 403 Forbidden at https://a.test/'), /blocking/);
  assert.equal(siteProblem('Category name cannot be empty'), null);
  assert.equal(siteProblem('chapter 503 has no pages at https://a.test/403'), null);
});
