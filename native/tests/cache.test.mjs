import assert from 'node:assert/strict';
import { mkdtemp, readdir, rm, utimes } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { age, cacheKey, metadataCache } from '../catalog/cache.mjs';
import { createHash } from 'node:crypto';

test('ключи прежнего кэша сохраняют пробелы, кодировку и порядок метаданных', () => {
  const reference = String.raw`["\u043c\ud83d\udcfa", "Artist, Name", 123, null]`;
  assert.equal(cacheKey(['м📺', 'Artist, Name', 123, null]), createHash('sha256').update(reference).digest('hex'));
});

test('кэш учитывает маршрут, время жизни и файлы из будущего', async t => {
  const root = await mkdtemp(join(tmpdir(), 'kiz-cache-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const first = metadataCache(root, 'test', ['direct', 'song']);
  const rows = [{ source: 'yt', id: 'id' }];
  await first.save(rows);
  assert.deepEqual((await first.read(90)).rows, rows);
  assert.equal(await metadataCache(root, 'test', ['9000', 'song']).read(90), undefined);
  const [name] = await readdir(root);
  const file = join(root, name);
  for (const diff of [120, -120]) {
    const mtime = new Date(Date.now() - diff * 1000);
    await utimes(file, mtime, mtime);
    assert.equal(await first.read(90), undefined);
    assert.equal(Math.sign(await age(file)), Math.sign(diff));
  }
});
