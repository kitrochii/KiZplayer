import assert from 'node:assert/strict';
import test from 'node:test';
import { bestMatch, closest, matchImport, norm, similarity, song, version } from '../catalog/records.mjs';

test('нормализация учитывает кириллицу, совместимые символы и границы слов', () => {
  assert.equal(norm('  Ёж, ＡＢＣ (feat. Друг)'), 'еж abc');
  assert.equal(norm('словоft, １２'), 'словоft 12');
  assert.equal(version('Мой КАВЕР remix REWORK, кавер'), 'remix rework кавер');
  assert.equal(version('каверна изнутри'), '');
  assert.equal(similarity('abc', 'axc'), 2 / 3);
  assert.equal(similarity('', ''), 1);
});

test('дефисы внутри названия и псевдонимы не ломают сопоставление', () => {
  const row = song('плм', 'кхм-кхм', 123);
  for (const [artist, title] of [
    ['ПОЛМАТЕРИ', 'кхм-кхм'], ['Канал', 'Кхм-кхм- ПОЛМАТЕРИ'], ['Канал', 'ПОЛМАТЕРИ — Кхм-кхм'],
  ]) assert.ok(matchImport(row, song(artist, title, 122)) > 0.95);
  for (const [artist, title] of [['другой', 'кхм-кхм'], ['плм', 'кхм-кхм (slowed)']]) {
    assert.equal(matchImport(row, song(artist, title, 122)), 0);
  }
});

test('подмена отсекает короткие фрагменты, другие версии и похожие имена', () => {
  const row = song('Singer', 'Song', 238);
  for (const title of ['Song - Singer (Cover)', 'Song - Singer Remix', 'Song (feat. Someone) [live]', 'Song - Singerr']) {
    assert.equal(matchImport(row, song('Канал', title, 238)), 0);
  }
  assert.equal(matchImport(row, song('Singer', 'Song', 30)), 0);
  assert.equal(matchImport(row, song('Singer', 'Song', 200)), 0);
  assert.ok(matchImport(row, song('Канал', 'Singer — Song (Official Audio)', 236)));
  const match = bestMatch(row, [song('Singer', 'Song', 100), row], closest);
  assert.equal(match.best, row);
  assert.equal(match.rating, 1);
});
