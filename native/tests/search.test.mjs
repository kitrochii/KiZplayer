import assert from 'node:assert/strict';
import test from 'node:test';
import { search, searchPreferred } from '../catalog/search.mjs';

const hit = { source: 'yt', id: 'id', title: 'Song', artist: 'Singer' };
const query = 'Singer Song';

test('приоритетный каталог не повторяется и сам решает запрос при попадании', async () => {
  for (const source of ['yt', 'sc', 'bc']) {
    const calls = [];
    let found = true;
    const lookup = async (provider, text, { interactive }) => {
      assert.equal(text, query);
      assert.ok(interactive);
      calls.push(provider);
      return provider !== source || found ? [{ ...hit, source: provider }] : [];
    };
    const run = fallback => searchPreferred(source, query, lookup, undefined, fallback);
    assert.deepEqual(await run(true), [{ ...hit, source }]);
    assert.deepEqual(calls.splice(0), [source]);
    found = false;
    assert.deepEqual(await run(false), []);
    assert.deepEqual(calls.splice(0), [source]);
    assert.equal((await run(true)).length, 2);
    assert.deepEqual(calls.sort(), ['bc', 'sc', 'yt']);
  }
});

test('показываем первую ошибку, если альтернативы пусты или тоже недоступны', async () => {
  const failure = Error('timeout');
  const attempt = other => searchPreferred('sc', query, source => {
    if (source === 'sc') throw failure;
    return other();
  }, undefined, true);
  assert.deepEqual(await attempt(() => [hit]), [hit]);
  await assert.rejects(attempt(() => []), failure);
  await assert.rejects(attempt(() => { throw Error('other'); }), failure);
});

test('первый результат закрепляется до конца поиска, дубли убираются', async () => {
  const gate = Promise.withResolvers();
  const early = [];
  const lookup = async source => {
    if (source === 'yt') return [hit, hit, { ...hit, id: 'duplicate' }];
    if (source !== 'sc') throw Error('лишний вызов');
    await gate.promise;
    return [{ ...hit, source }, { ...hit, id: 'live', title: 'Song (live)' }];
  };
  const rows = await search(query, lookup, batch => {
    early.push(...batch);
    gate.resolve();
  }, 'bc');
  assert.deepEqual(early, [hit]);
  assert.equal(rows[0], hit);
  assert.equal(rows.length, 3);
});

test('прямую ссылку передаём только её каталогу', async () => {
  for (const [url, provider] of [['https://soundcloud.com/u/song?si=q', 'sc'], ['https://youtu.be/abcd', 'yt']]) {
    const calls = [];
    await search(url, (...args) => { calls.push(args); return []; });
    assert.deepEqual(calls, [[provider, url]]);
  }
});
