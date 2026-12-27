import { execFileSync } from 'node:child_process';
import {
  copyFileSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync,
  readdirSync, renameSync, rmSync, statSync, writeFileSync,
} from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { copyAdapters, installDependencies } from './adapters.mjs';
import { installTools, sha256 } from './tools.mjs';

const legacy = ['runtime', 'media_lib', 'live.py', 'music_cache.py', '__pycache__'];

export function releaseVersion(root) {
  const manifest = readFileSync(join(root, 'native/Cargo.toml'), 'utf8');
  const match = /^version\s*=\s*"(\d+\.\d+\.\d+)(?:\+([a-z]))?"/m.exec(manifest);
  if (!match) throw Error('Неверная версия в native/Cargo.toml');
  return match[1] + (match[2] ?? '');
}

function checkBinary(exe) {
  const data = readFileSync(exe).toString('latin1').toLowerCase();
  if (!data.startsWith('mz')) throw Error('Не найден исполняемый файл Windows');
  if (/(?:vcruntime140(?:_1)?|msvcp140)\.dll\0/.test(data)) {
    throw Error('Соберите KiZPlayer-NEO.exe через native/build.ps1 со статическим MSVC');
  }
}

function publish(work, dist, zip) {
  const target = join(dist, 'KiZPlayer-NEO');
  mkdirSync(target, { recursive: true });
  if (!lstatSync(target).isDirectory()) throw Error('Недопустимый путь к сборке');
  const backup = mkdtempSync(join(dist, '.previous-'));
  mkdirSync(join(backup, 'KiZPlayer-NEO'));
  const files = [...readdirSync(join(work, 'KiZPlayer-NEO')), ...legacy];
  const entries = [...files.map(name => join('KiZPlayer-NEO', name)), zip, 'SHA256SUMS.txt'];
  const changes = [];
  try {
    for (const name of entries) {
      const old = join(dist, name);
      const next = join(work, name);
      const saved = join(backup, name);
      if (existsSync(old)) renameSync(old, saved);
      changes.push({ old, next, saved });
      if (existsSync(next)) renameSync(next, old);
    }
  } catch (error) {
    try {
      for (const { old, next, saved } of changes.reverse()) {
        if (existsSync(old)) renameSync(old, next);
        if (existsSync(saved)) renameSync(saved, old);
      }
    } catch (rollback) {
      throw new AggregateError([error, rollback], 'Предыдущая сборка сохранена в ' + backup);
    }
    rmSync(backup, { recursive: true });
    throw error;
  }
  rmSync(backup, { recursive: true });
}

export async function createWindowsZip(root, work, exe, reuse) {
  const app = join(work, 'KiZPlayer-NEO');
  const dist = join(root, 'dist');
  const version = releaseVersion(root);
  const zip = 'KiZPlayer-NEO-' + version + '-windows-x64.zip';
  checkBinary(exe);
  for (const file of [
    'tools/node.exe', 'tools/ffmpeg.exe', 'native/update.mjs', 'native/package.json',
    'native/media.mjs', 'native/services.mjs', 'native/import/spotify/archive.mjs',
    'native/node_modules/yauzl/index.js', 'native/node_modules/pend/index.js',
  ]) {
    const info = statSync(join(app, file));
    if (!info.isFile() || !info.size) throw Error('Неполная сборка, проверьте ' + file);
  }
  copyFileSync(exe, join(app, 'KiZPlayer-NEO.exe'));
  copyFileSync(join(root, 'RELEASE.md'), join(app, 'RELEASE.md'));
  copyFileSync(join(root, 'packaging/NOTICE.txt'), join(app, 'NOTICE.txt'));
  const launcher = 'KiZPlayer-NEO-DX12.cmd';
  const cmd = readFileSync(join(root, 'packaging', launcher), 'ascii');
  writeFileSync(join(app, launcher), cmd.replace(/\r?\n/g, '\r\n'), 'ascii');
  writeFileSync(join(app, 'portable.txt'), version, 'ascii');

  const archive = join(work, zip);
  const tar = process.platform === 'win32' ? 'tar.exe' : 'bsdtar';
  execFileSync(tar, ['--format=zip', '-cf', archive, '-C', work, 'KiZPlayer-NEO'], { windowsHide: true });
  const checksum = await sha256(archive);
  writeFileSync(join(work, 'SHA256SUMS.txt'), checksum + '  ' + zip + '\n', 'ascii');

  const config = 'native/telegram-api.json';
  const oldConfig = join(dist, 'KiZPlayer-NEO', config);
  if (reuse && !existsSync(join(app, config)) && existsSync(oldConfig)) {
    copyFileSync(oldConfig, join(app, config));
  }
  publish(work, dist, zip);
  return join(dist, zip);
}

async function main() {
  const { values } = parseArgs({ options: {
    exe: { type: 'string' },
    prepare: { type: 'boolean' },
    reuse: { type: 'boolean' },
  } });
  if (process.platform !== 'win32' || process.arch !== 'x64') throw Error('Нужна Windows x64');
  const root = resolve(import.meta.dirname, '..');
  const dist = join(root, 'dist');
  const exe = values.exe ? resolve(values.exe) : join(root, 'KiZPlayer-NEO.exe');
  if (!values.prepare && !existsSync(exe)) throw Error('Отсутствует ' + exe);
  mkdirSync(dist, { recursive: true });
  const work = mkdtempSync(join(dist, '.portable-'));
  const app = join(work, 'KiZPlayer-NEO');
  try {
    copyAdapters(root, app);
    installDependencies(app);
    await installTools(app, join(dist, 'downloads'), values.reuse && join(dist, 'KiZPlayer-NEO'));
    if (!values.prepare) {
      const zip = await createWindowsZip(root, work, exe, values.reuse);
      console.log(zip, statSync(zip).size);
    }
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  await main();
}
