import { decodeHTML } from 'entities';
import { httpsOn, json, text } from './http.mjs';
import { version } from './records.mjs';

const bcSearch = 'https://bandcamp.com/api/bcsearch_public_api/1/autocomplete_elastic';
const bcTrack = /^https:\/\/[a-z0-9-]+\.bandcamp\.com\/track\/[\p{L}\p{N}_-]+\/?$/u;
const bcId = /^\d{1,20}$/;
const auTracks = 'https://api.audius.co/v1/tracks/';
const auId = /^[a-zA-Z0-9]{1,64}$/;

function field(value) {
  return typeof value === 'string' ? value.trim() : '';
}

function duration(value) {
  const seconds = Number.isFinite(value) ? Math.round(value) : 0;
  return Number.isSafeInteger(seconds) && seconds > 0 ? seconds : 0;
}

function restricted(item) {
  return item.is_stream_gated || item.is_streamable === false || item.is_private || item.is_unlisted || item.is_delete;
}

export async function bandcamp(query) {
  const page = await json(bcSearch, {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ search_text: query, search_filter: 't', full_page: true }),
    timeout: 15_000, redirect: 'error',
  });
  const tracks = [];
  for (const item of page.auto.results) {
    if (item?.type !== 't' || restricted(item)) continue;
    const id = Number.isSafeInteger(item.id) ? String(item.id) : field(item.id);
    const url = field(item.item_url_path);
    const artist = field(item.band_name), title = field(item.name);
    if (!bcId.test(id) || !bcTrack.test(url) || !artist || !title) continue;
    const image = field(item.img);
    tracks.push({
      source: 'bc', id, artist, title, url, duration: 0,
      image: httpsOn(image, 'bcbits.com') || httpsOn(image, 'bandcamp.com') ? image : '',
    });
  }
  return tracks;
}

export async function bandcampStream(track) {
  if (typeof track.id !== 'string' || typeof track.url !== 'string'
    || !bcId.test(track.id) || !bcTrack.test(track.url)) throw Error('track');
  if (restricted(track)) throw Error('stream');
  const page = await text(track.url, { timeout: 17_000, redirect: 'error' });
  const album = /\bdata-tralbum=(["'])(.*?)\1/s.exec(page);
  if (!album) throw Error('stream');
  let entry;
  try {
    const data = JSON.parse(decodeHTML(album[2]));
    entry = data.trackinfo.find(item => String(item?.track_id) === track.id);
  } catch {
    throw Error('stream');
  }
  const url = field(entry?.file?.['mp3-128']);
  if (!entry || restricted(entry) || !httpsOn(url, 'bcbits.com') || !new URL(url).hostname.endsWith('.bcbits.com')) {
    throw Error('stream');
  }
  return { url, ext: 'mp3', duration: duration(track.duration) || duration(entry.duration) };
}

function audiusLink(item) {
  const path = field(item.permalink);
  const url = path.startsWith('/') && URL.parse(path, 'https://audius.co');
  return url && url.hostname === 'audius.co' && httpsOn(url, 'audius.co')
    ? url.href : 'https://audius.co/tracks/' + item.id;
}

export async function audius(query) {
  const params = new URLSearchParams({ query, limit: 32 });
  const page = await json(auTracks + 'search?' + params, { timeout: 10_000, redirect: 'error' });
  const tracks = [];
  for (const item of page.data) {
    if (item?.is_streamable !== true || restricted(item) || item.remix_of?.tracks?.length || version(item.tags)) continue;
    const id = field(item.id), artist = field(item.user?.name), title = field(item.title);
    const seconds = duration(item.duration);
    if (!auId.test(id) || !artist || !title || !seconds) continue;
    const image = field(item.artwork?.['480x480']);
    tracks.push({
      source: 'au', id, artist, title, duration: seconds, url: audiusLink(item),
      image: httpsOn(image, 'audius.co') ? image : '',
    });
  }
  return tracks;
}

export async function audiusStream(track) {
  if (typeof track.id !== 'string' || !auId.test(track.id)) throw Error('track');
  if (restricted(track)) throw Error('stream');
  return { url: auTracks + track.id + '/stream', ext: 'mp3', duration: duration(track.duration) };
}
