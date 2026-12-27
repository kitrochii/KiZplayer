import { execFileSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { createReadStream, createWriteStream } from 'node:fs';
import { chmod, copyFile, mkdir, mkdtemp, rename, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { pipeline } from 'node:stream/promises';
import { createGunzip } from 'node:zlib';

const nodeVersion = 'v22.24.0';
const nodeBase = 'https://nodejs.org/dist/' + nodeVersion;
const ffmpegBase = 'https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/';
const gpl = '8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903';
const ffmpeg = {
  win32: {
    archive: '8883a3dffbd0a16cf4ef95206ea05283f78908dbfb118f73c83f4951dcc06d77',
    binary: '04e1307997530f9cf2fe35cba2ca7e8875ca91da02f89d6c7243df819c94ad00',
    readme: 'a636a7183c58006351acbaf35303c0ed85c6e1320fd4e80de453ba6157de6311',
  },
  linux: {
    archive: 'bfe8a8fc511530457b528c48d77b5737527b504a3797a9bc4866aeca69c2dffa',
    binary: 'e7e7fb30477f717e6f55f9180a70386c62677ef8a4d4d1a5d948f4098aa3eb99',
    readme: '72f4b1b06d419d22ace6e7cc75f06826f90737345aa0b1736158929f4aacc537',
  },
};

export async function sha256(file) {
  const hash = createHash('sha256');
  await pipeline(createReadStream(file), hash);
  return hash.digest('hex');
}

async function matches(file, checksum) {
  try {
    return await sha256(file) === checksum;
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
    return false;
  }
}

export async function download(cache, file, url, checksum) {
  await mkdir(cache, { recursive: true });
  const path = join(cache, file);
  if (await matches(path, checksum)) return path;
  const partial = path + '.' + randomUUID() + '.part';
  try {
    const response = await fetch(url, { signal: AbortSignal.timeout(240000) });
    if (!response.ok || !response.url.startsWith('https://')) {
      throw Error('Ошибка загрузки ' + file + ' (HTTP ' + response.status + ')');
    }
    await pipeline(response.body, createWriteStream(partial, { flags: 'wx' }));
    if (!await matches(partial, checksum)) throw Error('Не совпадает SHA-256 для ' + file);
    await rename(partial, path);
    return path;
  } finally {
    await rm(partial, { force: true });
  }
}

async function windowsNode(tools, cache) {
  const node = await download(cache, 'node-' + nodeVersion + '.exe', nodeBase + '/win-x64/node.exe',
    'f691be7921d1e32d13307f3ed4ef16958d2ea36b69586c5a51043cbd220ca825');
  const license = await download(cache, 'node-' + nodeVersion + '-LICENSE',
    'https://raw.githubusercontent.com/nodejs/node/' + nodeVersion + '/LICENSE',
    'c738ae413cf561f174e34f6961f8ca458aae2369a73640dda6234c629b98bcc4');
  await copyFile(node, join(tools, 'node.exe'));
  await copyFile(license, join(tools, 'NODE-LICENSE.txt'));
}

async function linuxNode(tools, cache) {
  const name = 'node-' + nodeVersion + '-linux-x64';
  const archive = await download(cache, name + '.tar.xz', nodeBase + '/' + name + '.tar.xz',
    'd97f6cf3dcda8aac8401ffc168b0e6b6debb387a10816752e40e4bc88de33fa2');
  const work = await mkdtemp(join(tools, '.node-'));
  try {
    execFileSync('tar', ['-xJf', archive, '-C', work, name + '/bin/node', name + '/LICENSE']);
    await rename(join(work, name, 'bin/node'), join(tools, 'node'));
    await rename(join(work, name, 'LICENSE'), join(tools, 'NODE-LICENSE.txt'));
  } finally {
    await rm(work, { recursive: true, force: true });
  }
}

async function installEncoder(tools, cache, platform, previous) {
  const checks = ffmpeg[platform];
  const name = platform + '-x64';
  const file = platform === 'win32' ? 'ffmpeg.exe' : 'ffmpeg';
  const target = join(tools, file);
  const old = previous && join(previous, 'tools', file);
  if (old && await matches(old, checks.binary)) {
    await copyFile(old, target);
  } else {
    const archive = 'ffmpeg-' + name + '.gz';
    const path = await download(cache, archive, ffmpegBase + archive, checks.archive);
    await pipeline(createReadStream(path), createGunzip(), createWriteStream(target));
  }
  if (!await matches(target, checks.binary)) throw Error('Не совпадает SHA-256 для ' + file);
  if (platform === 'linux') await chmod(target, 0o755);
  const license = await download(cache, 'COPYING.GPLv3', ffmpegBase + name + '.LICENSE', gpl);
  const info = await download(cache, name + '.README', ffmpegBase + name + '.README', checks.readme);
  await copyFile(license, join(tools, 'COPYING.GPLv3'));
  await copyFile(info, join(tools, 'FFMPEG-README.txt'));
}

export async function installTools(destination, cache, previous) {
  if (process.arch !== 'x64' || !ffmpeg[process.platform]) throw Error('Нужны Windows или Linux x64');
  const windows = process.platform === 'win32';
  const tools = join(destination, 'tools');
  await mkdir(tools, { recursive: true });
  await (windows ? windowsNode : linuxNode)(tools, cache);
  await installEncoder(tools, cache, process.platform, previous);
  const options = { encoding: 'utf8', windowsHide: true };
  const version = execFileSync(join(tools, windows ? 'node.exe' : 'node'), ['--version'], options);
  if (version.trim() !== nodeVersion) throw Error('Неверная версия Node.js');
  execFileSync(join(tools, windows ? 'ffmpeg.exe' : 'ffmpeg'), ['-version'], options);
}
