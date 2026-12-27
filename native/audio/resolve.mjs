import { mkdir, readFile, rm, stat } from 'node:fs/promises';
import { basename, dirname, join } from 'node:path';
import { age, atomic, cacheKey, music } from '../catalog/cache.mjs';
import { reason } from '../catalog/errors.mjs';
import { cleanTitle, fold, song } from '../catalog/records.mjs';
import { streamInfo } from '../catalog/providers.mjs';
import { fetchAudio, checkAudio } from './cache.mjs';
import { candidates } from './candidates.mjs';
import { playbackRace } from './race.mjs';

const terminal = new Set(['disk', 'proxy', 'ffmpeg', 'tls-host', 'tls-date', 'tls-trust', 'tls-protocol']);
const preferredId = /^(sc|yt|bc|au):([\w-]{1,64})$/;

function failure(errors, original, first) {
  const primary = errors.get(original) ?? errors.get(first);
  if (primary && reason(primary) !== 'unavailable') return primary;
  for (const error of errors.values()) if (reason(error).startsWith('tls')) return error;
  return errors.get(original) ?? errors.get('yt') ?? errors.get(first) ?? Error('unavailable');
}

async function lane(source, delay, context) {
  const { race, first, track, row, auto, fetch, quality, directory, errors, restricted, recent, manual } = context;
  await race.wait(delay);
  const primary = source === first;
  const tried = new Set();
  if (manual && source === track.source) tried.add(track.id);
  const limit = !auto ? 1 : source === 'sc' ? 3 : 2;
  const done = () => race.signal.aborted || tried.size >= limit;

  function failed(error, searching = false) {
    if (race.signal.aborted) return;
    if (!errors.has(source)) errors.set(source, error);
    if (primary) race.release();
    const code = reason(error);
    if (terminal.has(code) || (searching && ['429', 'login'].includes(code))) throw error;
    if (searching) return;
    if (code === '429' || (source === 'yt' && ['login', 'timeout'].includes(code))) throw error;
    if (source === 'yt' && code === '403' && (recent || !auto)) throw error;
  }

  async function attempt(item) {
    if (done() || tried.has(item.id)) return;
    tried.add(item.id);
    try {
      await race.transfer(async signal => {
        const path = await fetch(item, quality, { directory, signal });
        if (source === 'yt' && recent) await rm(restricted, { force: true }).catch(() => {});
        return path;
      });
    } catch (error) {
      if (source === 'yt' && ['403', '429', 'login'].includes(reason(error))) {
        await atomic(restricted, '').catch(() => {});
      }
      failed(error);
    }
  }

  try {
    if (done()) return;
    const preferred = preferredId.exec(context.preferred);
    if (preferred && preferred[1] === source && source !== 'bc') {
      await attempt({ ...track, source, id: preferred[2], url: '' });
    }
    if (source === track.source) await attempt(track);
    if (done() || !row.artist || !row.title) return;
    for await (const item of candidates(source, context, done, failed)) {
      if (tried.has(item.id)) continue;
      if (!primary) await race.wait(3000);
      await attempt(item);
    }
  } finally {
    if (primary) race.release();
  }
}

export async function resolveOnline(track, quality, auto, options = {}) {
  const { directory = music, fetch = (item, rate, opts) => fetchAudio(item, rate, streamInfo, opts) } = options;
  const original = track.source;
  if (!['yt', 'bc', 'sc', 'sp'].includes(original)) throw Error('track');
  if (!auto && original !== 'sp') return fetch(track, quality, { directory });
  const artist = (track.artist ?? '').split(/[,;]/)[0];
  const title = track.title ?? '';
  const row = song(artist, cleanTitle(title) || title, track.duration);
  const restricted = join(directory, '.youtube-restricted');
  const elapsed = await age(restricted).catch(() => -1);
  const recent = elapsed >= 0 && elapsed < 180;
  let first = original === 'sp' ? (auto ? 'sc' : 'yt') : original;
  if (auto && original === 'yt' && recent && row.artist && row.title) first = 'sc';
  const preferred = auto && preferredId.test(track.recording) ? track.recording : '';
  if (preferred) first = preferred.split(':')[0];
  const manual = preferred === original + ':' + track.id;
  const errors = new Map();
  const race = playbackRace();
  if (manual) {
    try {
      return await fetch(track, quality, { directory });
    } catch (error) {
      if (['disk', 'ffmpeg'].includes(reason(error))) throw error;
      errors.set(original, error);
      race.release();
    }
  }
  const context = { ...options, track, row, auto, quality, first, manual, preferred, fetch, directory,
    restricted, recent, errors, race };
  const jobs = [() => lane(first, 0, context)];
  if (auto) {
    for (const [source, delay] of [['sc', 450], ['yt', recent ? 4500 : 1300], ['bc', 3500], ['au', 3500]]) {
      if (source !== first) jobs.push(() => lane(source, delay, context));
    }
  }
  return race.run(jobs, () => failure(errors, original, first));
}

export async function resolveTrack(track, quality, auto, options = {}) {
  const { directory = music, verify = checkAudio } = options;
  await mkdir(directory, { recursive: true });
  if (!auto || !track.artist || !track.title || !track.duration) return resolveOnline(track, quality, auto, options);
  const key = cacheKey([fold(track.artist.trim()), fold(track.title.trim()), track.duration]);
  const alias = join(directory, 'match-' + key + '.alt');
  if (track.source === 'sp' && !track.recording) {
    try {
      const file = await readFile(alias, 'utf8');
      if (/^[\w-]{1,68}\.(mp3|m4a)$/.test(file)) {
        const path = join(directory, file);
        await verify(path, track.duration);
        return path;
      }
    } catch {}
  }
  const path = await resolveOnline(track, quality, auto, options);
  if (dirname(path) === directory && (await stat(path).catch(() => undefined))?.isFile()) {
    await atomic(alias, basename(path)).catch(() => {});
  }
  return path;
}
