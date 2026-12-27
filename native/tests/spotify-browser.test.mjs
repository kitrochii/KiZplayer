import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { browserPlaylist, fullPlaylist } from '../import/spotify/browser.mjs';
import { portableShell } from '../import/spotify/engine.mjs';
import { collect, optionsFor, run } from '../spotify.cjs';

const key = 'a'.repeat(22);

test('используется только свой движок, настройки прямого соединения и прокси передаются Chromium', async () => {
  const out = [];
  const progress = (...args) => out.push(args);
  const result = await fullPlaylist(key, progress, {
    engine: async cb => {
      assert.equal(cb, progress);
      return 'portable-engine';
    },
    read: async (id, cb, shell) => {
      assert.equal(id, key);
      assert.equal(cb, progress);
      assert.equal(shell, 'portable-engine');
      return { name: 'list', tracks: [] };
    },
  });
  assert.deepEqual(result, { name: 'list', tracks: [] });
  assert.deepEqual(out, [[0, 1, 'read']]);
  const options = optionsFor('shell', { KIZ_HTTP_PORT: '8080', KIZ_SPOTIFY_BROWSER: 'personal' });
  assert.equal(options.executablePath, 'shell');
  assert.equal(options.chromiumSandbox, true);
  assert.equal(options.proxy.server, 'http://127.0.0.1:8080');
  assert.deepEqual(optionsFor('shell', { KIZ_HTTP_PORT: 'direct' }).args, ['--no-proxy-server']);
  assert.equal(optionsFor('shell', { KIZ_HTTP_PORT: '65536' }).proxy, undefined);
  await assert.rejects(fullPlaylist(key, progress, {
    engine: async () => { throw Error('corrupt'); }, read: assert.fail,
  }), /engine/);
});

test('неполный архив движка отклоняется и временная папка удаляется', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'kiz-engine-'));
  t.after(() => rm(directory, { recursive: true, force: true, maxRetries: 3 }));
  const options = {
    directory, platform: 'linux',
    request: async (url, init, timeout) => {
      assert.ok(url.startsWith('https://storage.googleapis.com/chrome-for-testing-public/'));
      assert.ok(url.endsWith('/chrome-headless-shell-linux64.zip'));
      assert.equal(init.redirect, 'manual');
      assert.ok(init.signal instanceof AbortSignal);
      assert.ok(timeout > 30_000);
      return new Response('incomplete');
    },
  };
  await assert.rejects(portableShell(() => {}, options), /truncated/);
  const folder = join(directory, 'spotify-engine');
  assert.deepEqual(await readdir(folder), []);
  const target = join(folder, '160.0.8195.19');
  await mkdir(target);
  const executable = join(target, 'chrome-headless-shell');
  await writeFile(executable, 'fake');
  assert.equal(await portableShell(assert.fail, { ...options, request: assert.fail }), executable);
});

test('обработчик импорта получает прогресс и результат по каналу Node', async () => {
  const progress = [];
  const result = await browserPlaylist(key, (...args) => progress.push(args), 'shell', (worker, args, options) => {
    assert.ok(worker.pathname.endsWith('/native/spotify.cjs'));
    assert.deepEqual(args, [key, 'shell']);
    assert.equal(options.stdio.at(-1), 'ipc');
    const workerProcess = new EventEmitter();
    queueMicrotask(() => {
      workerProcess.emit('message', { progress: [1, 2] });
      workerProcess.emit('message', { name: 'list', tracks: [{ title: 'a' }, null] });
      workerProcess.emit('close', 0);
    });
    return workerProcess;
  });
  assert.deepEqual(progress, [[1, 2, 'read']]);
  assert.deepEqual(result.tracks, [{ title: 'a' }, null]);
  await assert.rejects(browserPlaylist('invalid', assert.fail, 'shell'), /link/);
});

function pageFrom(batches) {
  return {
    evaluate: async (_, scrollTo) => scrollTo === undefined ? batches.shift() : undefined,
    waitForTimeout: async () => {},
  };
}

test('виртуальные строки собираются по позициям с пропусками и повторными показами', async () => {
  const a = { id: 'a' }, b = { id: 'b' };
  const page = pageFrom([
    { total: 4, name: 'List', rows: [[2, a], [0, a]] },
    { total: 4, name: 'List', rows: [[0, a], [1, null], [3, b]] },
  ]);
  const progress = [];
  const result = await collect(page, (...args) => progress.push(args));
  assert.deepEqual(result, { name: 'List', tracks: [a, null, a, b] });
  assert.deepEqual(progress, [[2, 4], [4, 4]]);
});

test('изменение списка и недостающие данные не дают сохранить неполный результат', async () => {
  const first = { total: 3, rows: [[0, { id: 'a' }]] };
  for (const second of [{ ...first, total: 4 }, { ...first, rows: [[0, { id: 'b' }]] }]) {
    await assert.rejects(collect(pageFrom([first, second]), () => {}), /changed/);
  }
  await assert.rejects(collect(pageFrom([first]), () => {}), /incomplete/);
  await assert.rejects(collect(pageFrom([{ total: 20_001 }]), () => {}), /spotify/);
});

test('отмена импорта закрывает временный браузер один раз', async () => {
  const ipc = Object.assign(new EventEmitter(), { connected: true });
  let closed = 0;
  const browser = {
    close: async () => { closed++; },
    newPage: async () => ({
      route: async () => {},
      goto: async () => {
        ipc.connected = false;
        ipc.emit('disconnect');
        throw Error('cancelled');
      },
    }),
  };
  await assert.rejects(run(key, 'shell', ipc, async () => browser), /cancelled/);
  assert.equal(closed, 1);
  assert.equal(ipc.listenerCount('disconnect'), 0);
});
