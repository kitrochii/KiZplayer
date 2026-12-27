import { bestMatch, closest, norm, song } from '../catalog/records.mjs';
import { scSearch } from '../catalog/soundcloud.mjs';
import { musicSearch } from '../catalog/youtube.mjs';

export async function resolveRow(row, { youtube = musicSearch, soundcloud = scSearch, score } = {}) {
  const { artist, title, direct } = row;
  if (!artist || !title || direct?.source === 'yt' || direct?.source === 'sp') return direct;
  const query = artist + ' ' + title;
  const songs = await youtube(query, 6).catch(() => []);
  const first = bestMatch(row, songs, score);
  if (first.rating >= 0.92) return first.best;
  if (direct) return direct;
  const alternatives = await soundcloud(query, 6).catch(() => []);
  const { rating, best } = bestMatch(row, alternatives, score, first);
  if (rating >= 0.85) return best;
}

export async function preview({ name, rows }, progress, sources) {
  if (!rows.length) throw Error('empty');
  const tracks = [], missing = [], seen = new Map();
  for (const [index, row] of rows.entries()) {
    const { artist, title, duration, direct } = row;
    let track = direct;
    if (artist && title && !['yt', 'sp'].includes(direct?.source)) {
      const key = JSON.stringify([artist, title, duration, direct?.source, direct?.id]);
      if (!seen.has(key)) seen.set(key, await resolveRow(row, sources));
      track = seen.get(key);
      progress(index + 1, rows.length);
    }
    if (track) tracks.push(track);
    else missing.push([index, [artist, title].filter(Boolean).join(' — ') || '—', duration]);
  }
  return { name, tracks, missing };
}

export async function replaceMissing(missing, { progress, accept }, search = scSearch) {
  const results = new Map(), matches = new Map();
  for (const [index, [position, label, duration]] of missing.entries()) {
    const split = label.indexOf(' — ');
    const row = split < 0 ? song('', label, duration) : song(label.slice(0, split), label.slice(split + 3), duration);
    const query = (row.artist + ' ' + row.title).trim();
    const key = JSON.stringify([row.artist, row.title, row.duration]);
    if (!matches.has(key)) {
      if (!results.has(query)) results.set(query, norm(query) ? await search(query, 15).catch(() => []) : []);
      matches.set(key, bestMatch(row, results.get(query), closest));
    }
    const { rating, best } = matches.get(key);
    if (rating >= 0.45) accept(position, best);
    progress(index + 1, missing.length);
  }
  return true;
}
