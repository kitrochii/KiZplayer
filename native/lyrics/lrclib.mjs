import { createHash } from 'node:crypto';
import { json } from '../catalog/http.mjs';
import { cleanTitle, compact, matcher } from './matching.mjs';

const source = 'LRCLIB';

function text(value) {
  return typeof value === 'string' && value.trim() ? value : '';
}

function seconds(value) {
  const number = Number(value);
  return number > 0 && number <= Number.MAX_SAFE_INTEGER ? number : 0;
}

export async function searchRows(title, artist, broad = false, fetchJson = json) {
  const url = new URL('https://lrclib.net/api/search');
  if (broad) {
    url.searchParams.set('q', (artist + ' ' + title).trim());
  } else {
    url.searchParams.set('track_name', title);
    if (artist) url.searchParams.set('artist_name', artist);
  }
  const rows = await fetchJson(url, { timeout: 11000 }, 8 * 1024 * 1024);
  if (!Array.isArray(rows)) throw Error('unavailable');
  return rows.filter(row => row && typeof row === 'object' && !Array.isArray(row)).map(row => ({
    trackName: text(row.trackName),
    artistName: text(row.artistName),
    duration: seconds(row.duration),
    syncedLyrics: text(row.syncedLyrics),
    plainLyrics: text(row.plainLyrics),
  }));
}

export async function lyricSearch(title, artist, duration, search = searchRows) {
  title = title.trim();
  artist = artist.trim();
  duration = seconds(duration);
  let rows = await search(title, artist);
  if (!rows.length) rows = await search(cleanTitle(title), artist, true);
  const target = compact(title);
  return rows.filter(row => row.trackName && (row.syncedLyrics || row.plainLyrics))
    .map(row => ({
      row,
      exact: compact(row.trackName) === target,
      timed: !!row.syncedLyrics,
      distance: duration ? Math.abs((row.duration || 0) - duration) : 0,
    }))
    .sort((a, b) => b.exact - a.exact || b.timed - a.timed || a.distance - b.distance)
    .slice(0, 20)
    .map(({ row, timed }) => ({
      title: row.trackName,
      artist: row.artistName || '',
      duration: Math.round(seconds(row.duration)),
      timed,
      text: row.syncedLyrics || row.plainLyrics,
    }));
}

export function selectLyrics(title, artist, duration, rows, previous) {
  if (!artist && rows.length >= 20) return {};
  const score = matcher(title, artist, duration);
  const matches = [];
  for (const row of rows) {
    const rank = score(row);
    if (rank) matches.push({ row, rank, distance: Math.abs((row.duration || 0) - duration) });
  }
  if (!artist) {
    const artists = new Set(matches.map(({ row }) => compact(row.artistName || '')));
    if (matches.length > 5 || artists.size !== 1 || artists.has('')) return {};
  }
  matches.sort((a, b) => b.rank - a.rank || a.distance - b.distance);
  let plain;
  for (const { row, rank, distance } of matches) {
    const aligned = duration > 0 ? distance <= 3 : rank >= 4;
    if (!artist && !aligned) continue;
    const lrc = text(row.syncedLyrics);
    if (aligned && lrc) {
      const fingerprint = createHash('sha256').update(lrc.trim()).digest('hex');
      if (fingerprint !== previous) return { source, lrc, fingerprint };
    }
    if (!plain && text(row.plainLyrics)) plain = { source, text: row.plainLyrics };
  }
  return plain ?? {};
}
