import assert from 'node:assert/strict';
import test from 'node:test';
import { readPlaylist, vkPage } from '../import/playlists.mjs';
import { preview, replaceMissing, resolveRow } from '../import/match.mjs';
import { song } from '../catalog/records.mjs';

const track = { source: 'sc', id: '1', artist: 'A', title: 'B', duration: 100 };
const upload = { ...track, source: 'yt', id: 'first' };

test('VK разбирает экранированный JSON и запасную разметку', async () => {
  const page = '<title>Микс | VK</title><div data-audio="[1,2,3,&quot;B&quot;,&quot;A&quot;,100]"></div>';
  assert.deepEqual(vkPage(page), { name: 'Микс', rows: [song('A', 'B', 100)] });
  const html = '<div class="audio_item"><div class="audio_item__artist"><a>A &amp; C</a></div>' +
    '<span class="audio_item__title">B</span></div>';
  const links = [];
  const result = await readPlaylist('https://vk.ru/music/playlist/-1_3_hash', null, { text: async url => {
    links.push(url);
    return links.length === 1 ? '' : html;
  } });
  assert.deepEqual(result.rows, [song('A & C', 'B')]);
  assert.deepEqual(links, ['https://vk.com/widget_playlist.php?oid=-1&playlist_id=3&hash=hash',
    'https://vk.com/music/playlist/-1_3_hash']);
});

test('старые и новые ссылки Яндекс Музыки сохраняют повторы', async () => {
  const uuid = '11111111-2222-3333-4444-555555555555';
  const paths = [];
  const entry = { track: { artists: [{ name: 'A' }], title: 'B', durationMs: 100100 } };
  const json = async url => {
    paths.push(url);
    return { result: { title: 'List', tracks: [entry, entry] } };
  };
  for (const path of ['users/test/playlists/45', 'playlists/' + uuid]) {
    const list = await readPlaylist('https://music.yandex.ru/' + path, null, { json });
    assert.deepEqual(list.rows, [song('A', 'B', 100), song('A', 'B', 100)]);
  }
  assert.deepEqual(paths, ['https://api.music.yandex.net/users/test/playlists/45',
    'https://api.music.yandex.net/playlist/' + uuid]);
});

test('обрабатываем только разрешённые ссылки и проверяем адрес после редиректа', async () => {
  const sources = {
    expand: async () => 'https://soundcloud.com/user/sets/test',
    soundcloud: async path => path, youtube: async id => id, spotify: async id => id,
  };
  assert.equal(await readPlaylist('https://on.soundcloud.com/abc', null, sources), 'user/sets/test');
  assert.equal(await readPlaylist('https://youtu.be/x?list=PLdemo', null, sources), 'PLdemo');
  assert.equal(await readPlaylist('spotify:playlist:test', null, sources), 'spotify:playlist:test');
  sources.expand = async () => 'http://127.0.0.1/test';
  for (const url of ['https://vk.cc/id', 'file:///local', 'https://vk.com.evil/list', 'https://vk.com:9000/list',
    'https://evil@vk.com/music/playlist/1_2', 'https://soundcloud.com@127.0.0.1/secret']) {
    await assert.rejects(readPlaylist(url, null, sources), /link/);
  }
});

test('слабое совпадение уступает прямому источнику, равенство сохраняет первый результат', async () => {
  let rating = 0.919, comparisons = 0, requests = 0;
  const sources = {
    youtube: async () => [upload, { ...upload, id: 'second' }],
    soundcloud: async () => { requests++; return [track]; },
    score() { comparisons++; return rating; },
  };
  const direct = song('A', 'B', 100, track);
  assert.equal(await resolveRow(direct, sources), track);
  rating = 0.92;
  assert.equal(await resolveRow(direct, sources), upload);
  assert.equal(requests, 0);
  rating = 0.85;
  comparisons = 0;
  assert.equal(await resolveRow(song('A', 'B', 100), sources), upload);
  assert.equal(comparisons, 3);
  assert.equal(requests, 1);
});

test('предпросмотр запрашивает повторы один раз и сохраняет места под отсутствующие треки', async () => {
  let calls = 0;
  const sources = {
    youtube: async () => { calls++; return [{ ...upload, title: 'B (remix)' }]; },
    soundcloud: async () => [track],
  };
  const row = song('A', 'B', 100), rows = [row, song('', ''), song('A', 'B', 100, upload), row];
  const result = await preview({ name: 'Mix', rows }, () => {}, sources);
  assert.deepEqual(result, { name: 'Mix', tracks: [track, upload, track], missing: [[1, '—', 0]] });
  assert.equal(calls, 1);
  await assert.rejects(preview({ name: 'Mix', rows: [] }), /empty/);
});

test('массовая замена переживает ошибку и учитывает длительность при повторном запросе', async () => {
  const positions = [], steps = [];
  const missing = [[1, 'N — M', 50], [3, 'A — B', 100], [5, 'A — B', 200], [7, 'A — B', 100]];
  let calls = 0;
  await replaceMissing(missing, {
    progress: (...args) => steps.push(args),
    accept: (index, item) => positions.push([index, item.id]),
  }, async () => {
    if (++calls === 1) throw Error('timeout');
    return [track, { ...track, id: '2' }, { ...track, id: '3', duration: 200 }];
  });
  assert.equal(calls, 2);
  assert.deepEqual(positions, [[3, '1'], [5, '3'], [7, '1']]);
  assert.deepEqual(steps, [[1, 4], [2, 4], [3, 4], [4, 4]]);
});
