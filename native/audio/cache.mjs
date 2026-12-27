import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { copyFile, link, lstat, mkdir, mkdtemp, rename, rm, stat } from 'node:fs/promises';
import { extname, join, resolve } from 'node:path';
import { promisify } from 'node:util';
import { music } from '../catalog/cache.mjs';
import { saveStream } from './stream.mjs';

const run = promisify(execFile);
const tool = process.platform === 'win32' ? 'ffmpeg.exe' : 'ffmpeg';
const bundled = resolve(import.meta.dirname, '..', '..', 'tools', tool);
const encoder = existsSync(bundled) ? bundled : tool;
const inputArgs = ['-nostdin', '-hide_banner', '-protocol_whitelist', 'file,pipe',
  '-format_whitelist', 'mov,mp4,m4a,3gp,3g2,mj2,mp3,ogg,matroska,webm,aac,mpegts,wav'];

export function encoderVersion() {
  return run(encoder, ['-version'], { timeout: 6000, windowsHide: true });
}

async function ffmpeg(path, args, signal) {
  try {
    const { stderr } = await run(encoder, [...inputArgs, '-i', path, '-map', '0:a:0', ...args],
      { timeout: 120000, windowsHide: true, signal });
    return stderr;
  } catch (error) {
    if (signal?.aborted) throw signal.reason;
    if (error.code === 'ENOENT' || error.killed) throw Error('ffmpeg');
    if (/no space left|permission denied|read-only file system/i.test(error.stderr)) throw Error('disk');
    throw Error('audio');
  }
}

export function checkDuration(actual, expected) {
  if (!(actual > 0) || !Number.isFinite(actual)) throw Error('duration');
  if (expected > 40 && actual <= 31) throw Error('preview');
  if (expected && Math.abs(actual - expected) > Math.max(8, expected * 0.045)) throw Error('duration');
}

export async function checkAudio(path, expected, signal) {
  const info = await ffmpeg(path, ['-t', '0.1', '-f', 'null', '-'], signal);
  const match = /Duration:\s*(\d+):(\d+):([\d.]+)/.exec(info);
  checkDuration(match && +match[1] * 3600 + +match[2] * 60 + +match[3], expected);
}

export async function publishOnce(path, destination) {
  try {
    await link(path, destination);
    return;
  } catch (error) {
    if (!['EEXIST', 'ENOTSUP', 'EPERM', 'ENOSYS', 'EXDEV'].includes(error.code)) throw error;
  }
  const current = await lstat(destination).catch(error => {
    if (error.code !== 'ENOENT') throw error;
  });
  if (current && !current.isFile()) throw Error('disk');
  if (!current?.size) await rename(path, destination);
}

async function publish(raw, stem, quality, duration, directory, signal) {
  const rate = ['64', '96'].includes(quality) ? quality : undefined;
  let path = raw;
  if (rate || !['.m4a', '.mp3'].includes(extname(raw))) {
    path = raw + '.m4a';
    await ffmpeg(raw, ['-v', 'error', '-vn', '-c:a', 'aac', '-b:a', (rate ?? '192') + 'k', path], signal);
  }
  await checkAudio(path, duration, signal);
  signal?.throwIfAborted();
  const destination = join(directory, stem + extname(path));
  await publishOnce(path, destination);
  return destination;
}

export async function withWorkspace(directory, action) {
  await mkdir(directory, { recursive: true });
  const tmp = await mkdtemp(join(directory, '.track-'));
  try {
    return await action(tmp);
  } finally {
    await rm(tmp, { recursive: true, force: true, maxRetries: 3 });
  }
}

export async function fetchAudio(track, quality, getSource, { directory = music, signal } = {}) {
  if (!['yt', 'sc', 'bc', 'au'].includes(track.source) || !/^[\w-]{1,64}$/.test(track.id)) {
    throw Error('track');
  }
  const stem = track.source === 'yt' ? track.id : track.source + '-' + track.id;
  for (const ext of ['.m4a', '.mp3', '.webm']) {
    const file = join(directory, stem + ext);
    const info = await stat(file).catch(() => undefined);
    if (!info?.isFile() || !info.size) continue;
    if (ext === '.webm') {
      return withWorkspace(directory, async tmp => {
        const raw = join(tmp, 'old.webm');
        await copyFile(file, raw);
        return publish(raw, stem, quality, track.duration, directory, signal);
      });
    }
    await checkAudio(file, track.duration, signal);
    return file;
  }
  const source = await getSource(track, quality);
  signal?.throwIfAborted();
  if (!['m4a', 'mp3', 'webm', 'ogg', 'aac'].includes(source.ext)) throw Error('audio');
  return withWorkspace(directory, async tmp => {
    const raw = join(tmp, 'track.' + (source.hls ? 'stream' : source.ext));
    await saveStream(source, raw, { signal });
    return publish(raw, stem, quality, track.duration || source.duration, directory, signal);
  });
}
