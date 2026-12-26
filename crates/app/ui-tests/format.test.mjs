import assert from 'node:assert/strict';
import test from 'node:test';
import { bytes, chapterName, languageName, plural, preferredBranch, sentence, timeAgo } from '../ui/js/format.js';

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
