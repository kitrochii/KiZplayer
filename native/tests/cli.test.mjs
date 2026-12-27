import assert from 'node:assert/strict';
import test from 'node:test';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

function execute(t, file, action, input) {
  const directory = mkdtempSync(join(tmpdir(), 'kiz-cli-'));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const cli = join(dirname(import.meta.dirname), file);
  const result = spawnSync(process.execPath, ['--use-system-ca', cli, action], {
    input,
    cwd: directory, timeout: 15000, windowsHide: true, encoding: 'utf8',
    env: { ...process.env, PATH: '', KIZ_HTTP_PORT: 'direct', KIZ_DATA: directory },
  });
  assert.equal(result.status, 0, String(result.error ?? result.stderr));
  return result.stdout.trim().split('\n').map(line => JSON.parse(line));
}

function adapter(t, file, action, data) {
  const replies = execute(t, file, action, JSON.stringify(data) + '\n');
  assert.equal(replies.length, 1);
  return replies[0];
}

test('адаптеры стартуют с пустым PATH из чужой рабочей папки', t => {
  assert.deepEqual(adapter(t, 'services.mjs', 'replace', []), { result: true });
  assert.deepEqual(adapter(t, 'services.mjs', 'import', 'file:///local'), { error: 'import' });
  assert.deepEqual(adapter(t, 'media.mjs', 'spotify-track', { query: 'invalid' }), []);
});

test('YouTube отвечает на несколько запросов в одном процессе', t => {
  const input = '{"video":"invalid"}\n{"query":""}\n{"video":""}\n';
  assert.deepEqual(execute(t, 'media.mjs', 'youtube-lyrics', input), [{}, [], {}]);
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
