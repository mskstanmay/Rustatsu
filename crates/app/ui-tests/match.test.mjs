import assert from 'node:assert/strict';
import test from 'node:test';
import { beforeApostrophe, beginnings, didYouMean, plain, rank, rankTitle, typos } from '../ui/js/match.js';

test('words are compared without case, accents and apostrophes', () => {
  assert.equal(plain('Omniscient Reader’s  Viewpoint!'), 'omniscient readers viewpoint');
  assert.equal(plain('Pokémon'), 'pokemon');
  assert.equal(plain('ワンピース'), plain('ワンピース'));
  assert.equal(typos('berserk', 'bersekr'), 1);
  assert.equal(typos('', 'abc'), 3);
});

test('the title that was meant comes first', () => {
  const titles = ['Omniscient Reader', 'Omniscient Reader’s Viewpoint', 'Another Stories - Omniscient Reader’s Viewpoint dj'];
  const ranks = titles.map((t) => rank('omniscient reader', t));
  assert.equal(ranks[0], 2);
  assert.deepEqual([...ranks].sort((a, b) => b - a), ranks);
  assert.ok(ranks.every((r) => r > 0));
});

test('titles that only share a word are left out', () => {
  for (const title of ['Reader', 'The Omniscient One', 'Omniscient and Omnipotent Trap Master', '']) {
    assert.equal(rank("omniscent reader's", title), 0, title);
    assert.equal(rank('omniscient reader', title), 0, title);
  }
  assert.equal(rank('one piece', 'One Punch Man'), 0);
  assert.equal(rank('naruto', 'Boruto'), 0);
});

test('typing mistakes and shorter names still match', () => {
  assert.ok(rank("omniscent reader's", 'Omniscient Reader') > 0);
  assert.ok(rank('bersek', 'Berserk') > 0);
  assert.ok(rank('solo levling', 'Solo Leveling') > 0);
  // Looking for the title of one source on another.
  assert.ok(rank('Omniscient Reader’s Viewpoint', 'Omniscient Reader') > 0);
  assert.ok(rank('進撃', '進撃の巨人') > 1);
  assert.ok(rankTitle('attack on titan', { title: 'Shingeki no Kyojin', altTitles: ['Attack on Titan'] }) > 1.9);
});

test('suggests what was meant', () => {
  const titles = ['Reader', 'Omniscient Reader’s Viewpoint', 'The Omniscient One'];
  assert.equal(didYouMean("omniscent reader's", titles), 'Omniscient Reader');
  assert.equal(didYouMean('solo levling', ['Solo Leveling: Ragnarok']), 'Solo Leveling');
  assert.equal(didYouMean('omniscient reader', titles), null, 'spelled right');
  assert.equal(didYouMean('one pie', ['One Piece']), null, 'only cut short');
  assert.equal(didYouMean('something else', titles), null, 'nothing close');
  assert.equal(didYouMean('berserk', []), null);
});

test('other ways to ask a website', () => {
  assert.deepEqual(beginnings("omniscent reader's"), ['omnis', 'read']);
  assert.deepEqual(beginnings('one two'), []);
  assert.equal(beforeApostrophe("Omniscient Reader's Viewpoint"), 'Omniscient Reader');
  assert.equal(beforeApostrophe("I'm Here"), null);
  assert.equal(beforeApostrophe('Berserk'), null);
});
