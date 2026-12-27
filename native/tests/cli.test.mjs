import assert from 'node:assert/strict';
import test from 'node:test';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

function adapter(t, file, action, data) {
  const directory = mkdtempSync(join(tmpdir(), 'kiz-cli-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const cli = join(dirname(import.meta.dirname), file);
  const result = spawnSync(process.execPath, ['--use-system-ca', cli, action], {
    input: JSON.stringify(data) + '\n',
    cwd: directory, timeout: 15000, windowsHide: true, encoding: 'utf8',
    env: { ...process.env, PATH: '', KIZ_HTTP_PORT: 'direct', KIZ_DATA: directory },
  });
  assert.equal(result.status, 0, String(result.error ?? result.stderr));
  return JSON.parse(result.stdout);
}

test('адаптеры стартуют с пустым PATH из чужой рабочей папки', t => {
  assert.deepEqual(adapter(t, 'services.mjs', 'replace', []), { result: true });
  assert.deepEqual(adapter(t, 'services.mjs', 'import', 'file:///local'), { error: 'import' });
  assert.deepEqual(adapter(t, 'media.mjs', 'spotify-track', { query: 'invalid' }), []);
  assert.deepEqual(adapter(t, 'media.mjs', 'lyrics', { video: '', title: '', artist: '', duration: 0 }), {});
});

test('поиск принимает длинный запрос с переводами строк и нулём через stdin', t => {
  const query = 'spotify:track:' + 'т'.repeat(50_000) + '\n\0';
  assert.deepEqual(adapter(t, 'media.mjs', 'spotify-track', { query }), []);
});

test('адаптер отклоняет отсутствующий идентификатор и выход из папки', t => {
  for (const id of [undefined, '../x']) {
    const data = { track: { source: 'yt', id }, quality: '96', fallback: false };
    assert.deepEqual(adapter(t, 'media.mjs', 'resolve', data), { error: 'unavailable' });
  }
});
