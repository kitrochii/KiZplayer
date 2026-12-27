import { chmod, lstat, mkdir, mkdtemp, rename, rm } from 'node:fs/promises';
import { isAbsolute, join } from 'node:path';
import { data } from '../../catalog/cache.mjs';
import { timedFetch } from '../../catalog/http.mjs';
import { download } from '../../update/release.mjs';

const VERSION = '160.0.8195.19';
const builds = {
  win32: {
    platform: 'win64', exe: 'chrome-headless-shell.exe', size: 132248409,
    digest: '4dec27f774b4f0dd935c81fcddd480ec8bba5f80acc3d57331164966d7dd9e25',
  },
  linux: {
    platform: 'linux64', exe: 'chrome-headless-shell', size: 137509322,
    digest: '0809928b7d89fff5fbb0f135afd93b950be8d4260631eda83f9ab7bda23e5e2b',
  },
};

async function installed(path) {
  try {
    const file = await lstat(path);
    return file.isFile() && file.size > 0;
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
    return false;
  }
}

export async function portableShell(progress, {
  directory = data, platform = process.platform, request = timedFetch,
} = {}) {
  const build = builds[platform];
  if (!build || !directory || !isAbsolute(directory)) throw Error('engine');
  const folder = join(directory, 'spotify-engine');
  const target = join(folder, VERSION);
  const executable = join(target, build.exe);
  if (await installed(executable)) return executable;
  const name = 'chrome-headless-shell-' + build.platform;
  const url = ['https://storage.googleapis.com/chrome-for-testing-public', VERSION, build.platform, name + '.zip'].join('/');
  await mkdir(folder, { recursive: true });
  const temp = await mkdtemp(join(folder, '.install-'));
  try {
    const archive = join(temp, 'shell.zip');
    let percent = 0;
    progress(0, 100, 'engine');
    await download({ ...build, url }, archive,
      (url, options) => request(url, options, 15 * 60_000),
      (size, total) => {
        const next = Math.floor(size * 100 / total);
        if (next !== percent) progress(next, 100, 'engine');
        percent = next;
      });
    const { unpack } = await import('../../update/archive.mjs');
    const unpacked = await unpack(archive, temp, name);
    await chmod(join(unpacked, build.exe), 0o755);
    try {
      await rename(unpacked, target);
    } catch (error) {
      if (!await installed(executable)) throw error;
    }
    return executable;
  } finally {
    await rm(temp, { recursive: true, force: true, maxRetries: 3 });
  }
}
