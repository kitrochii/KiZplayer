import { encoderVersion } from '../audio/cache.mjs';
import { reason, transient } from './errors.mjs';
import { route, timedFetch } from './http.mjs';
import { audius, audiusStream, bandcamp, bandcampStream } from './other.mjs';
import { catalogs } from './search.mjs';
import { scSearch, scStream } from './soundcloud.mjs';
import { musicSearch, youtubeStream, youtubeUploads } from './youtube.mjs';

export async function lookup(source, query, {
  interactive = false, catalogOnly = false, diagnostic, songs = musicSearch, uploads = youtubeUploads, cloud = scSearch,
} = {}) {
  if (source === 'sc') {
    const limit = interactive && !query.includes('://') ? 200 : 22;
    return cloud(query, limit, { diagnostic });
  }
  if (source === 'bc') return bandcamp(query);
  if (source === 'au') return audius(query);
  if (source !== 'yt') throw Error('catalog');
  const link = /^https?:\/\//.test(query);
  let failure;
  try {
    const rows = await songs(query, interactive ? 100 : 20);
    if (rows.length || link || catalogOnly) return rows;
  } catch (error) {
    if (link || catalogOnly || (/^(proxy|tls)/.test(reason(error)) && !transient(error))) throw error;
    failure = error;
  }
  try {
    const unique = new Map();
    for (const row of await uploads(query)) if (!unique.has(row.id)) unique.set(row.id, row);
    return [...unique.values()];
  } catch (error) {
    throw failure ?? error;
  }
}

export function streamInfo(track, quality) {
  switch (track.source) {
    case 'sc': return scStream(track, quality);
    case 'yt': return youtubeStream(track.id, quality);
    case 'bc': return bandcampStream(track);
    case 'au': return audiusStream(track);
    default: throw Error('catalog');
  }
}

async function checkAddress(url) {
  const response = await timedFetch(url, { method: 'HEAD' }, 10000);
  await response.body?.cancel();
  if (!response.ok) throw Error('HTTP ' + response.status);
}

export async function probe({
  search = lookup, source = streamInfo, check = checkAddress, encoder = encoderVersion,
} = {}) {
  const result = { HTTPS: route().mode, 'Node.js': 'OK' };
  const jobs = Object.entries(catalogs).map(async ([provider, name]) => {
    const key = 'search:' + name;
    let track;
    try {
      [track] = await search(provider, 'public domain', { diagnostic: result });
      result[key] = track ? 'OK' : 'empty';
      if (!track) return;
    } catch (error) {
      result[key] = reason(error);
      return;
    }
    const audio = 'audio:' + name;
    try {
      const { url } = await source(track, 'best');
      await check(url);
      result[audio] = 'OK';
    } catch (error) {
      result[audio] = reason(error);
    }
  });
  const ffmpeg = encoder().then(() => 'OK', () => 'missing');
  await Promise.all(jobs);
  result.FFmpeg = await ffmpeg;
  return result;
}
