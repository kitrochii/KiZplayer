import { cacheKey } from '../catalog/cache.mjs';
import { browserAgent, text } from '../catalog/http.mjs';
import { song } from '../catalog/records.mjs';
import { fullPlaylist } from './spotify/browser.mjs';

const TRACK = /^(?:spotify:track:|https?:\/\/open\.spotify\.com\/(?:(?:intl-[\w-]+|embed)\/)?track\/)([a-zA-Z0-9]{22})\/?(?:[?#].*)?$/;
const PLAYLIST = /^(?:(?:intl-[\w-]+|embed|user\/[^/]+)\/)*playlist\/([a-zA-Z0-9]{22})$/;

function playlistId(link) {
  if (link.startsWith('spotify:')) return /^spotify:playlist:([a-zA-Z0-9]{22})$/.exec(link)?.[1];
  const url = URL.parse(link);
  if (!url || !['https:', 'http:'].includes(url.protocol) || url.port || url.username || url.password ||
    !['open.spotify.com', 'play.spotify.com'].includes(url.hostname)) return;
  try {
    const path = decodeURIComponent(url.pathname).replace(/^\/+|\/+$/g, '');
    return PLAYLIST.exec(path)?.[1];
  } catch {
    return;
  }
}

function fallbackId(artist, title, seconds, fromEmbed) {
  const value = fromEmbed && Number.isSafeInteger(seconds) ? JSON.rawJSON(seconds.toFixed(1)) : seconds;
  return cacheKey([artist, title, value]).slice(0, 32);
}

function row(item, fromEmbed = false) {
  const title = item?.title?.trim() || '';
  const artist = item?.artist?.replaceAll('\u00a0', ' ').trim() || '';
  if (!title || !artist) return song(artist, title);
  const seconds = item.duration;
  const rawId = item.id?.split(':').at(-1);
  const id = /^[a-zA-Z0-9]{22}$/.test(rawId) ? rawId : fallbackId(artist, title, seconds, fromEmbed);
  const image = item.image?.startsWith('https://i.scdn.co/') ? item.image : '';
  const duration = Number.isFinite(seconds) ? Math.max(0, seconds % 2 === 0.5 ? Math.floor(seconds) : Math.round(seconds)) : 0;
  return song(artist, title, duration, { source: 'sp', id, title, artist, duration, image });
}

async function entity(path, get) {
  const page = await get('https://open.spotify.com/embed/' + path, {
    headers: { 'User-Agent': browserAgent }, timeout: 16_000,
  });
  const script = /<script\b[^>]*\sid=["']__NEXT_DATA__["'][^>]*>(.*?)<\/script>/s.exec(page);
  if (!script) throw Error('spotify');
  try {
    const data = JSON.parse(script[1]).props.pageProps.state.data.entity;
    if (data) return data;
  } catch {}
  throw Error('spotify');
}

export async function spotifyTrack(query, { get = text } = {}) {
  const id = TRACK.exec(query.trim())?.[1];
  if (!id) return;
  const item = await entity('track/' + id, get);
  const artist = (item.artists ?? []).map(credit => credit?.name).filter(Boolean).join(', ');
  const { direct } = row({
    id, artist, title: item.title || item.name, duration: (item.duration || 0) / 1000,
  }, true);
  if (!direct) throw Error('spotify');
  return direct;
}

async function preview(id, get) {
  const item = await entity('playlist/' + id, get);
  if (!Array.isArray(item.trackList) || !item.trackList.length || item.trackList.length >= 100) return;
  const rows = item.trackList.map(t => row({
    id: t?.uri, artist: t?.subtitle, title: t?.title, duration: (t?.duration || 0) / 1000,
  }, true));
  if (rows.every(t => t.direct)) return { name: item.name || 'Spotify', rows };
}

export async function readSpotify(link, progress = () => {}, { get = text, full = fullPlaylist } = {}) {
  const track = await spotifyTrack(link, { get });
  if (track) return { name: track.title, rows: [song(track.artist, track.title, track.duration, track)] };
  const id = playlistId(link.trim());
  if (!id) throw Error('link');
  const short = await preview(id, get).catch(() => undefined);
  if (short) return short;
  const { name, tracks } = await full(id, progress);
  return { name, rows: tracks.map(item => row(item)) };
}
