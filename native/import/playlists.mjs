import { decodeHTML } from 'entities';
import { browserAgent, json, text, timedFetch } from '../catalog/http.mjs';
import { song } from '../catalog/records.mjs';
import { youtubeHosts, soundcloudHosts } from '../catalog/search.mjs';
import { scPlaylist } from '../catalog/soundcloud.mjs';
import { youtubePlaylist } from '../catalog/youtube.mjs';
import { readSpotify } from './spotify.mjs';

const short = new Set(['spotify.link', 'spotify.app.link', 'on.soundcloud.com', 'vk.cc']);
const destinations = new Set(['open.spotify.com', 'soundcloud.com', 'm.soundcloud.com', 'vk.com', 'vk.ru']);
const options = { timeout: 16000, headers: { 'User-Agent': browserAgent } };

function plain(value) {
  return decodeHTML(value.replace(/<[^>]+>/g, '')).trim();
}

export function vkPage(page) {
  const rows = [];
  for (const [, encoded] of page.matchAll(/data-audio=["']([^"']+)["']/g)) {
    try {
      const item = JSON.parse(decodeHTML(encoded));
      if (typeof item[4] === 'string' && typeof item[3] === 'string') {
        rows.push(song(decodeHTML(item[4]), decodeHTML(item[3]), Number(item[5]) || 0));
      }
    } catch {}
  }
  if (!rows.length) {
    for (const block of page.split(/class="[^"]*\b(?:audio_row|audio_item)\b[^"]*"/).slice(1)) {
      const artist = /(?:audio_row__performers|audio_item__artist)[^>]*>(.*?)<\/div>/s.exec(block);
      const title = /(?:audio_row__title_inner|audio_item__title)[^>]*>(.*?)<\/(?:span|div|a)>/s.exec(block);
      if (artist && title) rows.push(song(plain(artist[1]), plain(title[1])));
    }
  }
  const name = /<title>(.*?)<\/title>/s.exec(page)?.[1];
  return { name: name ? plain(name).split(' | ')[0] : 'VK Music', rows };
}

async function vk(url, path, get) {
  const key = /(?:audio_playlist|playlist\/)(-?\d+)_(\d+)(?:_([\w-]+))?/.exec(path + decodeURIComponent(url.search));
  if (!key) throw Error('link');
  const [, owner, number] = key;
  const access = key[3] || url.searchParams.get('access_key') || '';
  if (!/^[\w-]*$/.test(access)) throw Error('link');
  const widget = new URL('https://vk.com/widget_playlist.php');
  widget.search = new URLSearchParams({ oid: owner, playlist_id: number, hash: access });
  const canonical = 'https://vk.com/music/playlist/' + owner + '_' + number + (access ? '_' + access : '');
  for (const link of [widget.href, canonical]) {
    const page = await get(link, options).catch(() => '');
    const parsed = vkPage(page);
    if (parsed.rows.length) return parsed;
  }
  throw Error('vk');
}

async function yandex(path, get) {
  const old = /^users\/([\p{L}\d_.@-]+)\/playlists\/(\d+)$/u.exec(path);
  const recent = /^playlists\/([a-fA-F0-9-]{36})$/.exec(path);
  if (!old && !recent) throw Error('link');
  const api = old ? 'users/' + encodeURIComponent(old[1]) + '/playlists/' + old[2] : 'playlist/' + recent[1];
  const { result } = await get('https://api.music.yandex.net/' + api, options, 32_000_000);
  const rows = [];
  for (const { track } of result.tracks) {
    if (track?.artists?.[0]?.name && track.title) {
      rows.push(song(track.artists[0].name, track.title, (track.durationMs || 0) / 1000));
    }
  }
  return { name: result.title, rows };
}

async function expand(url) {
  const response = await timedFetch(url, { redirect: 'manual' }, 12000);
  await response.body?.cancel();
  return response.headers.get('location');
}

export async function readPlaylist(value, progress, sources = {}) {
  const link = value.trim();
  if (link.startsWith('spotify:')) return (sources.spotify ?? readSpotify)(link, progress);
  const url = URL.parse(link);
  if (!url || !['https:', 'http:'].includes(url.protocol) || url.username || url.password || url.port) {
    throw Error('link');
  }
  const host = url.hostname;
  const path = decodeURIComponent(url.pathname).replace(/^\/+|\/+$/g, '');
  if (host === 'open.spotify.com' || host === 'play.spotify.com') {
    return (sources.spotify ?? readSpotify)(link, progress);
  }
  if (short.has(host) && /^[\w-]+$/.test(path)) {
    const target = await (sources.expand ?? expand)('https://' + host + '/' + path);
    if (destinations.has(URL.parse(target)?.hostname)) return readPlaylist(target, progress, sources);
  }
  if (youtubeHosts.has(host)) {
    const key = url.searchParams.get('list');
    if (key) return (sources.youtube ?? youtubePlaylist)(key, { progress });
  }
  if (/^music\.yandex\.(ru|com|kz|by|uz)$/.test(host)) return yandex(path, sources.json ?? json);
  if (/^(?:(?:m|music)\.)?vk\.(com|ru)$/.test(host)) return vk(url, path, sources.text ?? text);
  if (soundcloudHosts.has(host)) return (sources.soundcloud ?? scPlaylist)(path, progress);
  throw Error('link');
}
