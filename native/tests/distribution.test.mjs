import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { copyAdapters } from '../../packaging/adapters.mjs';

test('переносимые адаптеры загружаются из поставки при запуске из чужой папки', async t => {
  const root = resolve(import.meta.dirname, '../..');
  const work = await mkdtemp(join(tmpdir(), 'Проверка KiZplayer '));
  t.after(() => rm(work, { recursive: true, force: true }));
  const app = join(work, 'KiZplayer');
  copyAdapters(root, app);
  for (const file of ['spotify.cjs', 'cloud/merge.mjs', 'update.mjs', 'import/spotify/archive.mjs']) {
    const source = await readFile(join(root, 'native', file));
    assert.deepEqual(await readFile(join(app, 'native', file)), source);
  }
  const check = `
    import { download } from './KiZplayer/native/update.mjs';
    import { merge } from './KiZplayer/native/cloud/merge.mjs';
    if (typeof merge !== 'function' || typeof download !== 'function') throw Error('adapter');
  `;
  execFileSync(process.execPath, ['--input-type=module', '-e', check], {
    cwd: work, encoding: 'utf8', windowsHide: true, timeout: 10000,
  });
});
