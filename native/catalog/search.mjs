import { artistVariants, norm, version } from './records.mjs';
import { reason } from './errors.mjs';

export const catalogs = { sc: 'SoundCloud', yt: 'YouTube Music', bc: 'Bandcamp' };
export const youtubeHosts = new Set(['youtube.com', 'www.youtube.com', 'music.youtube.com', 'm.youtube.com', 'youtu.be']);
export const soundcloudHosts = new Set(['soundcloud.com', 'www.soundcloud.com', 'm.soundcloud.com']);

function ranker(query) {
  const phrase = norm(query), words = new Set(phrase.split(' ')), wanted = version(query);
  return track => {
    const artist = norm(track.artist), title = norm(track.title);
    const tokens = new Set((artist + ' ' + title).split(' '));
    let common = 0;
    for (const word of words) if (tokens.has(word)) common++;
    let exact = Number(phrase === title);
    for (const name of artistVariants(artist)) {
      if (phrase === name + ' ' + title || phrase === title + ' ' + name) exact = 2;
    }
    const rank = [exact, common, Number(version(track.title) === wanted), common / tokens.size, Number(track.source === 'sc')];
    const signature = JSON.stringify([track.source, artist, title, track.duration]);
    return { track, rank, signature };
  };
}

function compare(a, b) {
  for (let i = 0; i < a.rank.length; i++) {
    if (a.rank[i] !== b.rank[i]) return b.rank[i] - a.rank[i];
  }
  return 0;
}

export async function search(query, lookup, partial, exclude) {
  const host = URL.parse(query)?.hostname;
  if (soundcloudHosts.has(host)) return exclude === 'sc' ? [] : lookup('sc', query);
  if (youtubeHosts.has(host)) return exclude === 'yt' ? [] : lookup('yt', query);
  const sources = Object.keys(catalogs).filter(source => source !== exclude);
  const ranked = new Map(), errors = [];
  const rank = ranker(query);
  let pending = sources.length, pinned;
  await Promise.all(sources.map(async source => {
    try {
      const rows = await lookup(source, query, { interactive: true });
      let best;
      for (const item of rows) {
        const key = item.source + ':' + item.id;
        if (ranked.has(key)) continue;
        const entry = rank(item);
        ranked.set(key, entry);
        if (!best || compare(entry, best) < 0) best = entry;
      }
      if (partial && !pinned && pending > 1 && best?.rank[0]) {
        pinned = best;
        partial([best.track]);
      }
    } catch (error) {
      errors.push(error);
    } finally {
      pending--;
    }
  }));
  if (!ranked.size && errors.length) throw errors.find(e => reason(e).startsWith('tls')) ?? errors[0];
  const sorted = [...ranked.values()].sort(compare);
  if (pinned) sorted.unshift(pinned);
  const unique = new Map();
  for (const { track, signature } of sorted) if (!unique.has(signature)) unique.set(signature, track);
  return [...unique.values()];
}

export async function searchPreferred(source, query, lookup, partial, fallback) {
  let failure;
  try {
    const rows = await lookup(source, query, { interactive: true });
    if (rows.length || !fallback) return rows;
  } catch (error) {
    if (!fallback) throw error;
    failure = error;
  }
  try {
    const rows = await search(query, lookup, partial, source);
    if (!rows.length && failure) throw failure;
    return rows;
  } catch (error) {
    throw failure ?? error;
  }
}
