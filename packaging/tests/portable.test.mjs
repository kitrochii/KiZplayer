import assert from 'node:assert/strict';
import {
  existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { unpack as extract } from '../../native/import/spotify/archive.mjs';
import { createWindowsZip } from '../portable.mjs';
import { sha256 } from '../tools.mjs';

function put(root, name, data = name) {
  const file = join(root, name);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, data);
  return file;
}

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'Тест ZIP '));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const dist = join(root, 'dist');
  const work = join(dist, 'stage');
  const app = join(work, 'KiZPlayer-NEO');
  const old = join(dist, 'KiZPlayer-NEO');
  put(root, 'native/Cargo.toml', '[package]\nversion = "1.7.3+a"\n');
  put(root, 'packaging/NOTICE.txt');
  put(root, 'packaging/KiZPlayer-NEO-DX12.cmd', 'one\ntwo\r\n');
  put(root, 'RELEASE.md');
  const exe = put(root, 'KiZPlayer-NEO.exe', 'MZ test');
  for (const name of [
    'tools/node.exe', 'tools/ffmpeg.exe', 'native/update.mjs', 'native/import/spotify/archive.mjs',
    'native/media.mjs', 'native/services.mjs',
    'native/package.json', 'native/package-lock.json', 'native/node_modules/yauzl/index.js',
    'native/node_modules/pend/index.js',
  ]) put(app, name);
  return { root, dist, work, app, old, exe };
}

test('ZIP распаковывается, повторная сборка удаляет старые модули только из поставки', async t => {
  const { root, dist, work, old, exe } = fixture(t);
  const config = 'native/telegram-api.json';
  const legacy = [
    'native/sources.py', 'native/sources/providers.py', 'native/bridge.py', 'tools/playwright-core/old',
    'runtime/old.dll', 'media_lib/old', 'live.py', 'music_cache.py', '__pycache__/legacy',
  ];
  put(old, 'portable.txt', '1.7.2');
  for (const name of legacy) put(old, name);
  put(old, config, 'existing');
  put(old, 'file.txt', 'user');
  const zip = await createWindowsZip(root, work, exe, true);
  assert.equal(zip, join(dist, 'KiZPlayer-NEO-1.7.3a-windows-x64.zip'));
  const hash = await sha256(zip);
  assert.equal(readFileSync(join(dist, 'SHA256SUMS.txt'), 'ascii'),
    hash + '  KiZPlayer-NEO-1.7.3a-windows-x64.zip\n');
  const unpack = join(root, 'unpack');
  mkdirSync(unpack);
  const staged = await extract(zip, unpack, 'KiZPlayer-NEO');
  assert.equal(readFileSync(join(staged, 'portable.txt'), 'ascii'), '1.7.3a');
  assert.equal(readFileSync(join(staged, 'KiZPlayer-NEO-DX12.cmd'), 'ascii'), 'one\r\ntwo\r\n');
  assert.equal(readFileSync(join(old, config), 'utf8'), 'existing');
  assert.equal(readFileSync(join(old, 'file.txt'), 'utf8'), 'user');
  assert.ok(!existsSync(join(staged, config)));
  assert.ok(!existsSync(join(staged, 'file.txt')));
  for (const dir of [staged, old]) {
    for (const name of legacy) assert.ok(!existsSync(join(dir, name)), name);
    assert.ok(existsSync(join(dir, 'native/import/spotify/archive.mjs')));
  }
});

test('конфигурация сборки имеет приоритет и включается в архив', async t => {
  const { root, work, old, app, exe } = fixture(t);
  const config = 'native/telegram-api.json';
  put(old, config, 'previous');
  put(app, config, 'supplied');
  const zip = await createWindowsZip(root, work, exe, true);
  const unpack = join(root, 'unpack');
  mkdirSync(unpack);
  const staged = await extract(zip, unpack, 'KiZPlayer-NEO');
  assert.equal(readFileSync(join(staged, config), 'utf8'), 'supplied');
  assert.equal(readFileSync(join(old, config), 'utf8'), 'supplied');
});

test('неполный пакет или динамический MSVC не затрагивают предыдущую сборку', async t => {
  const { root, work, old, app, exe } = fixture(t);
  put(old, 'KiZPlayer-NEO.exe', 'previous');
  writeFileSync(exe, 'MZ VCRUNTIME140_1.dll\0');
  await assert.rejects(createWindowsZip(root, work, exe, true), /MSVC/);
  writeFileSync(exe, 'MZ test');
  writeFileSync(join(app, 'native/update.mjs'), '');
  await assert.rejects(createWindowsZip(root, work, exe, true), /update\.mjs/);
  assert.deepEqual(readdirSync(old), ['KiZPlayer-NEO.exe']);
  assert.equal(readFileSync(join(old, 'KiZPlayer-NEO.exe'), 'utf8'), 'previous');
});
