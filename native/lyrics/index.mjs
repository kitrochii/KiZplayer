import { musicSearch, youtubeWords } from '../catalog/youtube.mjs';
import { matcher, queriesFor } from './matching.mjs';
import { searchRows, selectLyrics } from './lrclib.mjs';

export { lyricSearch } from './lrclib.mjs';

async function catalogWords(queries, duration, video, search, words) {
  const [name, artist] = queries[0];
  const matches = queries.map(([title, author]) => matcher(title, author, duration));
  const candidates = await search((artist + ' ' + name).trim(), 8);
  let best;
  for (const item of candidates) {
    if (!item.id || item.id === video) continue;
    const distance = Math.abs((item.duration || 0) - duration);
    if (duration && distance > 3) continue;
    const row = { trackName: item.title, artistName: item.artist, duration: item.duration };
    const rank = Math.max(...matches.map(match => match(row)));
    if (rank < 3) continue;
    if (!best || rank > best.rank || (rank === best.rank && distance < best.distance)) {
      best = { id: item.id, rank, distance };
    }
  }
  if (best) return words(best.id);
}

export async function lyrics(video, title, artist, duration, previous = '', {
  words = youtubeWords, search = musicSearch, rows = searchRows,
} = {}) {
  duration = Math.max(0, Number(duration) || 0);
  let plain;
  if (previous !== 'youtube' && /^[\w-]{11}$/.test(video)) {
    try {
      const current = await words(video);
      if (current?.lines?.length) return current;
      if (current?.text) plain = current;
    } catch {}
  }

  const queries = queriesFor(title, artist);
  if (!queries.length) return plain ?? {};
  const named = queries.filter(([, credit]) => credit);
  let failure;
  try {
    for (const [name, credit] of named) {
      const source = await rows(name, credit);
      const found = selectLyrics(name, credit, duration, source, previous);
      if (found.lrc) return found;
      if (found.text) plain ??= found;
    }
    if (named.length) {
      const broad = await rows(...named[0], true);
      for (const [name, credit] of named) {
        const found = selectLyrics(name, credit, duration, broad, previous);
        if (found.lrc) return found;
        if (found.text) plain ??= found;
      }
    }
    const [name, credit] = queries.at(-1);
    if (!credit && duration && !plain) {
      const found = selectLyrics(name, credit, duration, await rows(name, credit), previous);
      if (found.lrc && !previous) return found;
      if (found.text) plain = found;
    }
  } catch (error) {
    failure = error;
  }

  if (named.length && previous !== 'youtube') {
    try {
      const candidate = await catalogWords(named, duration, video, search, words);
      if (candidate?.lines?.length || (candidate?.text && !plain)) return candidate;
    } catch {}
  }

  if (failure && !plain) throw failure;
  return plain ?? {};
}
