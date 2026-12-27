import assert from 'node:assert/strict';
import test from 'node:test';
import { mkdtemp, readdir, rm, utimes, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { candidateBatches } from '../audio/candidates.mjs';
import { resolveTrack } from '../audio/resolve.mjs';
import { playbackRace } from '../audio/race.mjs';

const original = { source: 'yt', id: 'original', artist: 'Singer', title: 'Song', duration: 180, image: 'cover' };
const imported = { ...original, source: 'sp' };
const alternate = { ...original, id: 'alternate' };

async function setup(t, overrides = {}) {
  const directory = await mkdtemp(join(tmpdir(), 'kiz-resolve-'));
  t.after(() => rm(directory, { recursive: true, force: true, maxRetries: 3 }));
  return {
    directory,
    uploads: async () => [],
    search: async () => [],
    fetch: async () => { throw Error('unavailable'); },
    ...overrides,
  };
}

test('метаданные кандидатов ограничены по времени и не содержат адрес потока', async t => {
  const { directory } = await setup(t);
  const rows = [{ ...original, url: 'private' }];
  let calls = 0;
  const search = async () => { calls++; return rows; };
  const batches = () => candidateBatches('yt', 'a b', 'catalog', search, directory);
  assert.deepEqual((await batches().next()).value, rows);
  const cached = batches();
  assert.equal((await cached.next()).value[0].url, undefined);
  assert.equal(calls, 1);
  assert.deepEqual((await cached.next()).value, rows);
  const [name] = await readdir(directory);
  const expired = new Date(Date.now() - 120000);
  await utimes(join(directory, name), expired, expired);
  assert.deepEqual((await batches().next()).value, rows);
  assert.equal(calls, 3);
});

test('выбранная запись идёт первой даже после предыдущего отказа YouTube', async t => {
  const calls = [];
  const options = await setup(t, { fetch: async track => { calls.push(track.id); return 'chosen.m4a'; } });
  await writeFile(join(options.directory, '.youtube-restricted'), '');
  const track = { ...original, recording: 'yt:original' };
  assert.equal(await resolveTrack(track, 'best', true, options), 'chosen.m4a');
  assert.deepEqual(calls, ['original']);
});

test('после пропажи сохранённой записи подбирается другая полная версия', async t => {
  const calls = [];
  const track = { ...imported, recording: 'sc:123' };
  const options = await setup(t, {
    search: async source => source === 'sc' ? [{ ...track, source, id: '456' }] : [],
    fetch: async item => {
      calls.push(item.id);
      if (calls.length === 2) throw Error('403');
      return item.id + '.m4a';
    },
  });
  assert.equal(await resolveTrack(track, 'best', true, options), '123.m4a');
  assert.equal(await resolveTrack(track, 'best', true, options), '456.m4a');
  assert.deepEqual(calls, ['123', '123', '456']);
});

test('альтернативная загрузка не меняет обложку и номер исходного трека', async t => {
  const calls = [];
  const track = { ...original };
  const options = await setup(t, {
    uploads: async () => [original, { ...alternate, id: 'wrong', duration: 210 },
      { ...alternate, id: 'remix', title: 'Song Remix' }, alternate],
    fetch: async item => {
      calls.push(item.id);
      if (item.id === 'original') throw Error('403');
      return 'other.m4a';
    },
  });
  assert.equal(await resolveTrack(track, 'best', true, options), 'other.m4a');
  assert.deepEqual(calls, ['original', 'alternate']);
  assert.deepEqual(track, original);
});

test('при отключённом подборе нет запросов к альтернативным каталогам', async t => {
  let searches = 0;
  const options = await setup(t, { search: async () => { searches++; return []; } });
  await assert.rejects(resolveTrack(original, 'best', false, options), /unavailable/);
  assert.equal(searches, 0);
});

test('короткое превью и ремикс не заменяют оригинал, доступная запись обходит недоступную', async t => {
  const calls = [];
  const sc = { ...original, source: 'sc' };
  const options = await setup(t, {
    search: async source => source !== 'sc' ? [] : [
      { ...sc, id: 'preview', duration: 30 }, { ...sc, id: 'remix', title: 'Song (remix)' },
      { ...sc, id: 'restricted' }, { ...sc, id: 'ok', artist: 'Uploader', title: 'Song - Singer' },
    ],
    fetch: async item => {
      calls.push(item.id);
      if (item.id === 'restricted') throw Error('unavailable');
      return 'song.m4a';
    },
  });
  assert.equal(await resolveTrack(imported, 'best', true, options), 'song.m4a');
  assert.deepEqual(calls, ['restricted', 'ok']);
});

test('медленный каталог не задерживает первый готовый ответ', { timeout: 2000 }, async t => {
  const slow = Promise.withResolvers(), started = Promise.withResolvers();
  let finished = false;
  const options = await setup(t, {
    search: async source => {
      if (source === 'sc') throw Error('timeout');
      if (source === 'bc') {
        started.resolve();
        await slow.promise;
        finished = true;
      }
      if (source !== 'au') return [];
      await started.promise;
      return [{ ...original, source, id: 'hit' }];
    },
    fetch: async () => 'full.mp3',
  });
  try {
    assert.equal(await resolveTrack(imported, 'best', true, options), 'full.mp3');
    assert.equal(finished, false);
  } finally {
    slow.resolve();
  }
});

test('в работе одновременно не больше двух передач и победитель отменяет остальные', async () => {
  const race = playbackRace(), pending = Promise.withResolvers();
  let active = 0, peak = 0;
  const job = i => () => race.transfer(async signal => {
    peak = Math.max(peak, ++active);
    if (i === 1) pending.resolve();
    await pending.promise;
    active--;
    return signal.aborted ? undefined : 'ok';
  });
  assert.equal(await race.run([job(0), job(1), job(2), job(3)], () => Error('unexpected')), 'ok');
  assert.equal(peak, 2);
  assert.ok(race.signal.aborted);
});

test('ошибка места на диске не маскируется отказом второго каталога', async t => {
  const options = await setup(t, { fetch: async () => { throw Error('disk'); } });
  await assert.rejects(resolveTrack(original, 'best', true, options), /disk/);
});

test('проверенный файл по прежним метаданным переиспользуется без поиска', async t => {
  const options = await setup(t);
  const path = join(options.directory, 'sc-123.m4a');
  await writeFile(path, 'fixture');
  const first = { ...original, source: 'sc', id: '123' };
  assert.equal(await resolveTrack(first, 'best', true, { ...options, fetch: async () => path }), path);
  const seen = [];
  const verify = async (...args) => seen.push(args);
  assert.equal(await resolveTrack(imported, 'best', true, { ...options, verify }), path);
  assert.deepEqual(seen, [[path, original.duration]]);
});

test('таймаут поиска песен оставляет одну попытку поиска видео', async t => {
  let count = 0;
  const options = await setup(t, {
    search: async (source, query, { catalogOnly }) => {
      if (source === 'sc') throw Error('timeout');
      if (source !== 'yt') return [];
      assert.ok(catalogOnly);
      throw Error('timeout');
    },
    uploads: async () => { count++; return [alternate]; },
    fetch: async item => item.id + '.m4a',
  });
  assert.equal(await resolveTrack(imported, 'best', true, options), 'alternate.m4a');
  assert.equal(count, 1);
});

test('освободившееся место сразу переходит к ожидающему запросу', async () => {
  const race = playbackRace(), gate = Promise.withResolvers(), stop = Promise.withResolvers();
  let active = 0, peak = 0;
  const order = [];
  const start = index => race.transfer(async () => {
    order.push(index);
    peak = Math.max(peak, ++active);
    await (index === 1 ? gate : stop).promise;
    active--;
  });
  const jobs = [start(1), start(2), start(3)];
  gate.resolve();
  queueMicrotask(() => queueMicrotask(() => jobs.push(start(4))));
  await new Promise(resolve => setImmediate(resolve));
  stop.resolve();
  await Promise.all(jobs);
  assert.equal(peak, 2);
  assert.deepEqual(order, [1, 2, 3, 4]);
});
