import assert from 'node:assert/strict';
import test from 'node:test';
import { cleanTitle, matcher, queriesFor } from '../lyrics/matching.mjs';

test('служебные подписи и кредиты можно удалить, версию записи нужно оставить', () => {
  for (const text of [
    'Песня (feat. Б) [Official Audio]', 'Песня - Remastered 2021', '«Песня» [4K].FLAC',
    'Песня (при уч. Б) - официальный клип', '  Песня  ft. Б ',
  ]) assert.equal(cleanTitle(text), 'Песня');
  for (const version of ['Live', 'Slowed', 'Remix', 'Acoustic', 'кавер']) {
    assert.equal(cleanTitle('Песня (feat. Б) (' + version + ')'), 'Песня (' + version + ')');
    assert.equal(queriesFor('Песня - ' + version, 'Канал')[0][0], 'Песня - ' + version);
  }
});

test('исполнитель внутри заголовка и канал Topic дают уникальные варианты запроса', () => {
  assert.deepEqual(queriesFor('Автор — Песня (official audio)', 'Канал').slice(0, 2), [
    ['Песня', 'Автор'], ['Автор', 'Песня'],
  ]);
  assert.deepEqual(queriesFor('Песня', 'Автор - Topic'), [['Песня', 'Автор'], ['Автор', 'Песня'], ['Песня', '']]);
  assert.deepEqual(queriesFor('Раз', ''), []);
  assert.deepEqual(queriesFor('…', 'Автор'), []);
  assert.deepEqual(queriesFor('Номер', 'А, Б').slice(0, 3), [['Номер', 'А, Б'], ['Номер', 'А'], ['Номер', 'Б']]);
});

test('состав исполнителей сравнивается без учёта порядка, частичное совпадение требует близкой длины', () => {
  const match = matcher('Песня (feat. Б)', 'А, Б', 180);
  const row = { trackName: 'Песня', artistName: 'Б & А', duration: 180 };
  assert.equal(match(row), 4);
  assert.equal(match({ ...row, artistName: 'А' }), 3);
  assert.equal(match({ ...row, artistName: 'А', duration: 184 }), 0);
  assert.equal(match({ ...row, artistName: 'Б, В' }), 0);
  assert.equal(match({ ...row, trackName: 'А — Песня' }), 2);
  assert.equal(match({ ...row, trackName: 'Песня — А', duration: 184 }), 0);
  assert.equal(match({ ...row, trackName: 'Песня (live)' }), 0);
});

test('латинские диакритические знаки не мешают поиску, й остаётся отдельной буквой', () => {
  const match = matcher('Май', 'Écho', 0);
  assert.equal(match({ trackName: 'май', artistName: 'Echo' }), 5);
  assert.equal(match({ trackName: 'Маи', artistName: 'Écho' }), 0);
  assert.equal(match({ trackName: 'Май', artistName: 'Echo' }), 5);
});
