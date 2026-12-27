import assert from 'node:assert/strict';
import test from 'node:test';
import { lookup, probe } from '../catalog/providers.mjs';

test('расширенный поиск запускается только по запросу пользователя', async () => {
  const calls = [];
  const search = async (q, n) => { calls.push(n); return [{ id: 'hit' }]; };
  for (const source of ['sc', 'yt']) {
    await lookup(source, 'q', { songs: search, cloud: search, interactive: true });
    await lookup(source, 'q', { songs: search, cloud: search });
  }
  assert.deepEqual(calls, [200, 22, 100, 20]);
});

test('подменяем сломанный поиск музыки роликами, не скрывая ошибки соединения', async () => {
  const first = { id: 'a', artist: 'One' };
  let failure = Error('parse');
  const sources = {
    songs: async () => { throw failure; },
    uploads: async () => [first, { ...first, artist: 'Two' }],
  };
  assert.deepEqual(await lookup('yt', 'song', sources), [first]);
  await assert.rejects(lookup('yt', 'song', { ...sources, catalogOnly: true }), failure);
  await assert.rejects(lookup('yt', 'https://youtu.be/example', sources), failure);
  failure = Error('certificate has expired');
  await assert.rejects(lookup('yt', 'song', sources), failure);
});

test('диагностика проверяет адрес, не запрашивая тело файла и не меняя кэш', async () => {
  const checks = [];
  const report = await probe({
    search: async provider => {
      if (provider === 'bc') return [];
      if (provider === 'yt') throw Error('timeout');
      return [{ source: provider, id: 'one' }];
    },
    source: async track => ({ url: 'https://example.org/' + track.id }),
    check: async url => { checks.push(url); throw Error('HTTP 403'); },
    encoder: async () => { throw Error('ENOENT'); },
  });
  assert.deepEqual(checks, ['https://example.org/one']);
  assert.equal(report['search:YouTube Music'], 'timeout');
  assert.equal(report['search:SoundCloud'], 'OK');
  assert.equal(report['audio:SoundCloud'], '403');
  assert.equal(report['search:Bandcamp'], 'empty');
  assert.equal(report['audio:Bandcamp'], undefined);
  assert.equal(report.FFmpeg, 'missing');
  assert.equal(report['Node.js'], 'OK');
});
