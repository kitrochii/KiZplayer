import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdtemp, readdir, rm, utimes } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { scPlaylist, scSearch, scStream, scTrack } from '../catalog/soundcloud.mjs';

const item = {
  kind: 'track', id: 123, user: { username: 'Singer' }, title: 'Singer - Track', duration: 123000,
  artwork_url: 'https://i1.sndcdn.com/art-large.jpg', permalink_url: 'https://soundcloud.com/user/song',
};
const track = scTrack(item);

test('поиск извлекает только метаданные, прямая ссылка разрешается ровно один раз', async () => {
  const keys = [];
  const client = {
    tracks: { search: async params => { keys.push(params); return { collection: [item, { kind: 'user' }] }; } },
    resolve: { get: async url => { keys.push(url); return item; } },
  };
  assert.deepEqual(await scSearch('song', 200, { client, directory: null }), [track]);
  assert.deepEqual(await scSearch(item.permalink_url + '?si=q', 22, { client }), [track]);
  assert.deepEqual(keys, [{ q: 'song', limit: 200 }, item.permalink_url]);
  assert.deepEqual(track, { id: '123', source: 'sc', title: 'Track', artist: 'Singer', duration: 123,
    image: 'https://i1.sndcdn.com/art-t500x500.jpg', url: item.permalink_url });
});

test('кэш повторно используется после сбоя, но не скрывает проблемы TLS и диагностику', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'kiz-sc-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  let calls = 0, failure;
  const client = { tracks: { search: async () => {
    calls++;
    if (failure) throw Error(failure);
    if (calls % 2) throw Error('timeout');
    return { collection: [item] };
  } } };
  const lookup = (query = 'song', diagnostic) => scSearch(query, 22, { client, directory, diagnostic });
  assert.deepEqual(await lookup(), [track]);
  assert.deepEqual(await lookup(), [track]);
  assert.equal(calls, 2);
  const [name] = await readdir(join(directory, 'sc-search'));
  const hourAgo = new Date(Date.now() - 3_600_000);
  await utimes(join(directory, 'sc-search', name), hourAgo, hourAgo);
  failure = 'timeout';
  assert.deepEqual(await lookup(), [track]);
  await assert.rejects(lookup('other'), /timeout/);
  await assert.rejects(lookup('song', {}), /timeout/);
  failure = 'HTTP 429';
  assert.deepEqual(await lookup(), [track]);
  failure = 'certificate has expired';
  await assert.rejects(lookup(), /expired/);
  failure = undefined;
  calls = 0;
  const diagnostic = {};
  await lookup('song', diagnostic);
  assert.deepEqual(diagnostic, { 'SoundCloud · 1': 'timeout', 'SoundCloud · IPv4': 'OK' });
});

test('запрос недостающих метаданных наборами сохраняет повторы и пропуски', async () => {
  const client = {
    resolve: { get: async () => ({ kind: 'playlist', title: 'Mix', tracks: [item, { id: 45 }, null, { id: 45 }] }) },
    tracks: { getArray: async ids => { assert.deepEqual(ids, [45]); return [{ ...item, id: 45 }]; } },
  };
  const { rows } = await scPlaylist('user/sets/list', undefined, client);
  assert.deepEqual(rows.map(row => row.direct?.id), ['123', '45', undefined, '45']);
  assert.equal(rows[1].artist, 'Singer');
  await assert.rejects(scPlaylist('other', undefined, client), /link/);
});

test('не берём превью, поток с чужим номером, ограниченные или зашифрованные записи', async () => {
  const open = { url: 'https://api-v2.soundcloud.com/media/test', format: { protocol: 'progressive', mime_type: 'audio/mpeg' } };
  const data = { ...item, streamable: true, policy: 'ALLOW', media: { transcodings: [
    { ...open, snipped: true }, { ...open, format: { protocol: 'encrypted', mime_type: 'audio/mpeg' } },
  ] } };
  const url = 'https://cf.sndcdn.com/track.mp3';
  const client = { api: { getV2: async () => data }, util: { streamLink: async () => url } };
  const run = () => scStream(track, 'best', client);
  await assert.rejects(run(), /unavailable/);
  data.media.transcodings.push(open);
  assert.deepEqual(await run(), { url, ext: 'mp3', hls: false, duration: 123 });
  data.policy = 'SNIP';
  await assert.rejects(run(), /unavailable/);
  data.policy = 'ALLOW';
  data.id = 456;
  await assert.rejects(run(), /unavailable/);
});

test('получение открытого потока повторяется только после временной ошибки', async () => {
  for (const [failure, expected] of [['timeout', 2], ['certificate has expired', 1], ['HTTP 429', 1]]) {
    let calls = 0;
    const client = {
      api: { getV2: async () => {
        if (++calls === 1) throw Error(failure);
        const format = { protocol: 'progressive', mime_type: 'audio/mpeg' };
        const media = { transcodings: [{ format, url: 'https://api-v2.soundcloud.com/media/test' }] };
        return { ...item, media, streamable: true };
      } },
      util: { streamLink: async () => 'https://cf.sndcdn.com/test' },
    };
    if (expected === 1) await assert.rejects(scStream(track, 'best', client), Error(failure));
    else assert.equal((await scStream(track, 'best', client)).ext, 'mp3');
    assert.equal(calls, expected);
  }
});
