import assert from 'node:assert/strict';
import { mkdtemp, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { download } from '../tools.mjs';

const checksum = 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad';
const url = 'https://example.invalid/tool';

async function cacheDir(t) {
  const cache = await mkdtemp(join(tmpdir(), 'kiz-tools-'));
  t.after(() => rm(cache, { recursive: true, force: true }));
  return cache;
}

test('кэш повторно используется только после проверки SHA-256', async t => {
  const cache = await cacheDir(t);
  const path = join(cache, 'tool');
  await writeFile(path, 'old');
  const fetch = t.mock.method(globalThis, 'fetch', async () => ({
    url, ok: true, body: new Response('abc').body,
  }));
  assert.equal(await download(cache, 'tool', url, checksum), path);
  assert.equal(await readFile(path, 'utf8'), 'abc');
  assert.equal(await download(cache, 'tool', url, checksum), path);
  assert.equal(fetch.mock.callCount(), 1);
});

test('неверный файл не попадает в кэш и не оставляет частичную загрузку', async t => {
  const cache = await cacheDir(t);
  t.mock.method(globalThis, 'fetch', async () => ({
    url, ok: true, body: new Response('wrong').body,
  }));
  await assert.rejects(download(cache, 'tool', url, checksum), /SHA-256/);
  assert.deepEqual(await readdir(cache), []);
});
