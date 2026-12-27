import assert from 'node:assert/strict';
import test from 'node:test';
import { lyrics } from '../lyrics/index.mjs';

const song = {
  trackName: 'Номер', artistName: 'Группа', duration: 132, plainLyrics: 'plain', syncedLyrics: '[00:01]timed',
};
const video = 'abcdefghijk';
const timed = { source: 'YouTube Music', lines: [[2.5, 'new']] };
const plain = { source: 'YouTube Music', text: 'untimed' };
const offline = { rows: async () => [], words: async () => ({}), search: async () => [] };

test('загрузка с именем исполнителя внутри заголовка допускает оба порядка имён', async () => {
  const rows = async (name, artist, broad) => !broad && artist === 'Группа' && name === 'номер' ? [song] : [];
  for (const title of ['номер - Группа', 'Группа — номер (official audio)']) {
    const find = duration => lyrics('', title, 'Канал', duration, '', { ...offline, rows });
    assert.equal((await find(133)).lrc, song.syncedLyrics);
    assert.deepEqual(await find(150), { source: 'LRCLIB', text: 'plain' });
  }
});

test('поиск только по названию допускает один однозначный результат известной длины', async () => {
  const rows = [song];
  const find = (duration, previous = '') => lyrics('', 'номер', 'Канал', duration, previous, {
    ...offline, rows: async (name, artist) => artist ? [] : rows,
  });
  assert.equal((await find('132')).lrc, song.syncedLyrics);
  assert.deepEqual(await find(0), {});
  assert.deepEqual(await find(160), {});
  assert.deepEqual(await find(132, 'youtube'), {});
  rows.push({ trackName: 'Номер', artistName: 'Другой', duration: 200 });
  assert.deepEqual(await find(132), {});
});

test('при обновлении дубли пропускаются, подбирается подходящая запись каталога', async () => {
  const source = { ...offline, rows: async () => [song, song] };
  const first = await lyrics('', 'Номер', 'Группа', 132, '', source);
  const item = { id: 'correct', artist: 'Группа', title: 'Номер', duration: 132 };
  const requests = [];
  const found = await lyrics('', 'Номер', 'Группа', 132, first.fingerprint, {
    ...source,
    search: async (query, limit) => {
      requests.push([query, limit]);
      return [
        { ...item, title: 'Номер (Live)', id: 'live' },
        { ...item, artist: 'Другой', id: 'other' },
        { ...item, duration: 146, id: 'long' },
        { ...item, duration: 130, id: 'other-length' },
        item,
      ];
    },
    words: async id => { requests.push(id); return timed; },
  });
  assert.deepEqual(found, timed);
  assert.deepEqual(requests, [['Группа Номер', 8], 'correct']);
});

test('синхронный ответ исходного видео останавливает поиск, при обновлении видео пропускается', async () => {
  const calls = [];
  const api = {
    ...offline,
    words: async id => { calls.push(id); return timed; },
    rows: async () => { calls.push('rows'); return [song]; },
    search: async () => { calls.push('search'); return []; },
  };
  assert.deepEqual(await lyrics(video, 'Номер', 'Группа', 132, '', api), timed);
  assert.deepEqual(calls, [video]);
  const next = await lyrics(video, 'Номер', 'Группа', 132, 'youtube', api);
  assert.equal(next.lrc, song.syncedLyrics);
  assert.deepEqual(calls, [video, 'rows']);
});

test('обычный текст сохраняется при сбое, синхронный из расширенного поиска предпочтительнее', async () => {
  const fail = async () => { throw Error('timeout'); };
  const api = { words: async () => plain, rows: fail, search: fail };
  assert.deepEqual(await lyrics(video, 'Номер', 'Группа', 132, '', api), plain);
  await assert.rejects(lyrics('', 'Номер', 'Группа', 132, '', api), /timeout/);
  const broad = { ...api, rows: async (name, artist, extended) => extended ? [song] : [] };
  assert.equal((await lyrics(video, 'Номер', 'Группа', 132, '', broad)).lrc, song.syncedLyrics);
});

test('повторно запрашивать исходное видео и совпадения другого исполнителя не нужно', async () => {
  const calls = [];
  const api = {
    ...offline,
    search: async () => [
      { id: video, artist: 'Группа', title: 'Номер', duration: 132 },
      { id: 'other', artist: 'Гость', title: 'Номер', duration: 132 },
    ],
    words: async id => { calls.push(id); return {}; },
  };
  assert.deepEqual(await lyrics(video, 'Номер', 'Группа', 132, '', api), {});
  assert.deepEqual(calls, [video]);
});
