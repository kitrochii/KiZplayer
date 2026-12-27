import { join } from 'node:path';
import { Soundcloud } from 'soundcloud.ts';
import { data, metadataCache } from './cache.mjs';
import { reason, transient } from './errors.mjs';
import { httpsOn, retryNetwork } from './http.mjs';
import { song } from './records.mjs';

const sdk = new Soundcloud();
const idPattern = /^\d{1,20}$/;
const trackUrl = /^https?:\/\/(?:(?:www|m)\.)?soundcloud\.com\/([\w-]+\/[\w-]+)\/?(?:[?#].*)?$/;

export function scTrack(item, playlist = false) {
  if (!idPattern.test(item?.id) || !item.title || (item.kind && item.kind !== 'track')) return;
  let artist = item.publisher_metadata?.artist || item.user?.username || 'SoundCloud';
  let title = item.title;
  const split = title.indexOf(' - ');
  if (split > 0 && (playlist || title.slice(0, split).toLowerCase() === artist.toLowerCase())) {
    if (playlist) artist = title.slice(0, split);
    title = title.slice(split + 3);
  }
  const image = item.artwork_url || item.user?.avatar_url;
  return {
    id: String(item.id), source: 'sc', title: title.trim(), artist: artist.trim(),
    duration: Math.round((item.full_duration || item.duration || 0) / 1000),
    image: httpsOn(image, 'sndcdn.com') ? image.replace(/-(?:large|small|t300x300)\./, '-t500x500.') : '',
    url: trackUrl.test(item.permalink_url) ? item.permalink_url : '',
  };
}

async function search(client, query, limit) {
  const match = trackUrl.exec(query);
  const items = match ? [await client.resolve.get('https://soundcloud.com/' + match[1], true)]
    : (await client.tracks.search({ q: query, limit })).collection;
  return items.slice(0, limit).map(item => scTrack(item)).filter(Boolean);
}

export async function scSearch(query, limit = 22, { client = sdk, directory = data, diagnostic } = {}) {
  const cache = directory && !diagnostic && !query.includes('://')
    ? metadataCache(join(directory, 'sc-search'), '', [process.env.KIZ_HTTP_PORT, query, limit])
    : undefined;
  const entry = await cache?.read(86400);
  if (entry?.elapsed < 120) return entry.rows;
  try {
    const rows = await retryNetwork(async ipv4 => {
      try {
        const rows = await search(client, query, limit);
        if (diagnostic && ipv4) diagnostic['SoundCloud · IPv4'] = 'OK';
        return rows;
      } catch (error) {
        if (diagnostic && !ipv4 && transient(error)) diagnostic['SoundCloud · 1'] = reason(error);
        throw error;
      }
    });
    await cache?.save(rows);
    return rows;
  } catch (error) {
    if (entry && (reason(error) === '429' || transient(error))) return entry.rows;
    throw error;
  }
}

export async function scPlaylist(path, progress, client = sdk) {
  if (!/^[\w-]+\/sets\/[\w-]+$/.test(path)) throw Error('link');
  const playlist = await retryNetwork(() => client.resolve.get('https://soundcloud.com/' + path, true));
  if (playlist?.kind !== 'playlist' || !Array.isArray(playlist.tracks)) throw Error('link');
  if (playlist.tracks.length > 20000) throw Error('incomplete');
  const rows = [];
  for (let offset = 0; offset < playlist.tracks.length; offset += 50) {
    const batch = playlist.tracks.slice(offset, offset + 50);
    const missing = batch.filter(t => t && !t.title && Number.isSafeInteger(t.id));
    const ids = [...new Set(missing.map(t => t.id))];
    const details = ids.length ? await retryNetwork(() => client.tracks.getArray(ids)) : [];
    const byId = new Map(details.map(t => [t.id, t]));
    for (const item of batch) {
      const track = scTrack(byId.get(item?.id) ?? item, true);
      rows.push(track ? song(track.artist, track.title, track.duration, track) : song('', ''));
    }
    progress?.(rows.length, playlist.tracks.length, 'read');
  }
  return { name: playlist.title || 'SoundCloud', rows };
}

export function scStream(track, quality, client = sdk) {
  return retryNetwork(() => openTrack(track, quality, client));
}

async function openTrack(track, quality, client) {
  if (!idPattern.test(track.id)) throw Error('track');
  let item;
  try {
    item = await client.api.getV2('/tracks/' + track.id);
  } catch (error) {
    const match = trackUrl.exec(track.url);
    if (!match || reason(error) !== 'unavailable' || transient(error)) throw error;
    item = await client.resolve.get('https://soundcloud.com/' + match[1], true);
  }
  if (String(item?.id) !== track.id || !item.streamable || (item.policy && item.policy !== 'ALLOW')) {
    throw Error('unavailable');
  }
  const choices = (item.media?.transcodings ?? []).filter(t => !t.snipped && !t.preset?.includes('preview') &&
    ['progressive', 'hls'].includes(t.format?.protocol) && httpsOn(t.url, 'soundcloud.com') &&
    /^audio\/(?:mpeg|mp4|ogg)/.test(t.format.mime_type));
  const order = t => (t.format.protocol === 'progressive' ? 0 : 2) +
    Number((t.quality === 'hq') !== (quality === 'best'));
  for (const selected of choices.sort((a, b) => order(a) - order(b))) {
    const media = { transcodings: [selected] };
    const url = await client.util.streamLink({ ...item, media }, selected.format.protocol);
    if (!httpsOn(url, 'sndcdn.com')) continue;
    const mime = selected.format.mime_type.split(';')[0];
    const ext = { 'audio/mpeg': 'mp3', 'audio/mp4': 'm4a', 'audio/ogg': 'ogg' }[mime];
    return { url, ext, hls: selected.format.protocol === 'hls', duration: scTrack(item)?.duration };
  }
  throw Error('unavailable');
}
