import assert from 'node:assert/strict';
import test from 'node:test';
import { lyricSearch, searchRows, selectLyrics } from '../lyrics/lrclib.mjs';

const row = {
  trackName: 'Номер', artistName: 'Группа', duration: 180,
  syncedLyrics: '[00:02]fixture', plainLyrics: 'plain',
};

test('точный и расширенный поиск передают значения без подмены параметров', async () => {
  const search = async (url, { timeout }, limit) => {
    assert.equal(url.origin, 'https://lrclib.net');
    assert.equal(url.pathname, '/api/search');
    assert.ok(timeout > 0 && limit > 0);
    calls.push(Object.fromEntries(url.searchParams));
    return [null, 8, [], row, { artistName: 7, duration: -1, plainLyrics: '  ' }];
  };
  const calls = [];
  const [first, invalid] = await searchRows('А & Б', 'X+Y', false, search);
  await searchRows('А & Б', 'X+Y', true, search);
  await searchRows('А & Б', '', false, search);
  assert.deepEqual(calls, [
    { track_name: 'А & Б', artist_name: 'X+Y' },
    { q: 'X+Y А & Б' },
    { track_name: 'А & Б' },
  ]);
  assert.deepEqual(first, row);
  assert.equal(invalid.duration, 0);
  assert.equal(invalid.artistName, '');
  assert.equal(invalid.plainLyrics, '');
  await assert.rejects(searchRows('А', 'Б', false, async () => ({})), /unavailable/);
});

test('без исполнителя проверяются все одноимённые записи до отбора по длительности и наличию текста', () => {
  const find = rows => selectLyrics('Номер', '', 180, rows);
  assert.equal(find([row]).lrc, row.syncedLyrics);
  assert.deepEqual(find([{ ...row, duration: 190 }]), {});
  assert.deepEqual(find([{ ...row, artistName: '' }]), {});
  assert.deepEqual(find([row, { trackName: 'Номер', artistName: 'Другой', duration: 230 }]), {});
  assert.deepEqual(find(Array(6).fill(row)), {});
  assert.deepEqual(find([row, ...Array(19).fill({ trackName: 'Тёзка' })]), {});
});

test('при обновлении пропускается тот же текст с другой обвязкой пробелов', () => {
  const first = selectLyrics('Номер', 'Группа', 180, [row]);
  assert.match(first.fingerprint, /^[0-9a-f]{64}$/);
  const repeated = { ...row, syncedLyrics: '  ' + row.syncedLyrics + '\n' };
  const other = { ...row, syncedLyrics: '[00:03]updated' };
  assert.deepEqual(selectLyrics('Номер', 'Группа', 180, [repeated], first.fingerprint),
    { source: 'LRCLIB', text: 'plain' });
  assert.equal(selectLyrics('Номер', 'Группа', 180, [repeated, other], first.fingerprint).lrc, other.syncedLyrics);
  assert.equal(selectLyrics('Номер', 'Группа', 0, [row]).lrc, row.syncedLyrics);
  assert.equal(selectLyrics('Номер', 'Группа', 190, [row]).text, row.plainLyrics);
});

test('ручной поиск показывает разные версии и не больше двадцати подходящих текстов', async () => {
  const variants = [
    { ...row, trackName: 'Номер (Live)' }, { ...row, syncedLyrics: '' },
    { ...row, duration: 195 }, { ...row, artistName: 'Другой', duration: 181.4 },
    { ...row, syncedLyrics: '', plainLyrics: '' },
  ];
  const found = await lyricSearch('  Номер ', ' ', '180', async () => variants);
  assert.deepEqual(found.map(r => [r.title, r.duration, r.timed]), [
    ['Номер', 181, true], ['Номер', 195, true], ['Номер', 180, false], ['Номер (Live)', 180, true],
  ]);
  assert.equal(found[0].artist, 'Другой');
  assert.equal(found[2].text, row.plainLyrics);
  const fallback = await lyricSearch('Номер (Official Audio)', 'Группа', 180,
    async (title, artist, broad) => {
      if (!broad) return [];
      assert.equal(title, 'Номер');
      assert.equal(artist, 'Группа');
      return Array(25).fill(row);
    });
  assert.equal(fallback.length, 20);
});
