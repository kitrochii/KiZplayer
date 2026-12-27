import { timedFetch, httpsOn } from './http.mjs';
import { song } from './records.mjs';
import { youtubeHosts } from './search.mjs';

let session;

const greyedOut = 'MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT';

class MusicMetadata extends Response {
  async json() {
    const raw = await this.text();
    if (!raw.includes(greyedOut) && !/"isAvailable"\s*:\s*false/.test(raw)) return JSON.parse(raw);
    return JSON.parse(raw, (key, item) => {
      if (key === 'musicResponsiveListItemRenderer' &&
          (item?.isAvailable === false || item?.displayPolicy === greyedOut)) {
        delete item.playlistItemData;
        delete item.navigationEndpoint;
      }
      return item;
    });
  }
}

export async function createClient(request = timedFetch) {
  const { Innertube, Log } = await import('youtubei.js/web.bundle');
  Log.setLevel(Log.Level.NONE);
  return Innertube.create({
    generate_session_locally: true, retrieve_player: false, retrieve_innertube_config: false,
    async fetch(input, options) {
      const response = await request(input, options, 12000);
      if (!response.ok || !/\/(browse|search)$/.test(new URL(input.url ?? input).pathname)) return response;
      return new MusicMetadata(response.body, response);
    },
  });
}

export function youtube() {
  return session ??= createClient();
}

const videoId = /^[a-zA-Z0-9_-]{11}$/;
const byline = value => String(value ?? '').replace(/ - Topic$/, '');

function artwork(pictures) {
  const image = pictures?.reduce((a, b) => a?.width >= b?.width ? a : b, null)?.url ?? '';
  return image.startsWith('https://') ? image.replace(/=w\d+-h\d+/, '=w480-h480') : '';
}

function track(item) {
  const artist = item.artists?.[0]?.name ?? item.authors?.[0]?.name ?? item.author?.name;
  if (!item.title || !artist) return;
  const row = song(artist, item.title, item.duration?.seconds);
  if (videoId.test(item.id) && item.is_available !== false) {
    row.direct = { source: 'yt', id: item.id, artist: row.artist, title: row.title,
      image: artwork(item.thumbnails), duration: row.duration };
  }
  return row;
}

export async function youtubePlaylist(key, { client, limit = 20000, progress } = {}) {
  if (!/^[\w-]{1,256}$/.test(key)) throw Error('link');
  let page = await (client ?? await youtube()).music.getPlaylist(key);
  const name = page.header?.title?.toString() || 'YouTube Music';
  const rows = [];
  for (;;) {
    const before = rows.length;
    for (const item of page.items) {
      const row = track(item);
      if (row) rows.push(row);
      else if (item.type === 'MusicResponsiveListItem') rows.push(song('', item.title ?? ''));
      if (rows.length === limit) break;
    }
    if (!page.has_continuation || rows.length === before || rows.length >= limit) break;
    progress?.(rows.length, null, 'read');
    page = await page.getContinuation();
  }
  if (limit === 20000 && page.has_continuation) throw Error('incomplete');
  return { name, rows };
}

async function fromLink(client, url) {
  const id = url.hostname === 'youtu.be' ? url.pathname.split('/')[1] : url.searchParams.get('v');
  if (videoId.test(id)) {
    const { basic_info: info } = await client.getBasicInfo(id);
    return [{ id, source: 'yt', title: info.title, artist: byline(info.author),
      duration: Math.round(info.duration ?? 0), image: artwork(info.thumbnail) }];
  }
  const key = url.searchParams.get('list');
  if (!key) return [];
  const { rows } = await youtubePlaylist(key, { client, limit: 100 });
  return rows.flatMap(row => row.direct ?? []);
}

export async function musicSearch(query, limit = 20, client) {
  client ??= await youtube();
  const url = URL.parse(query);
  if (youtubeHosts.has(url?.hostname)) return fromLink(client, url);
  let page = await client.music.search(query, { type: 'song' });
  const found = new Map(), continuations = new Set();
  for (;;) {
    const shelves = Array.isArray(page.contents) ? page.contents : [page.contents];
    for (const shelf of shelves) {
      for (const item of shelf?.contents ?? []) {
        const direct = track(item)?.direct;
        if (direct) found.set(direct.id, direct);
        if (found.size >= limit) return [...found.values()];
      }
    }
    const token = shelves.find(shelf => shelf?.continuation)?.continuation;
    if (!page.has_continuation || continuations.has(token)) break;
    continuations.add(token);
    try {
      page = await page.getContinuation();
    } catch {
      break;
    }
  }
  return [...found.values()];
}

export async function youtubeUploads(query, client) {
  const results = await (client ?? await youtube()).search(query, { type: 'video' });
  const tracks = [];
  for (const video of results.videos.slice(0, 8)) {
    if (!video.duration?.seconds || video.is_live || !videoId.test(video.id)) continue;
    const title = String(video.title).replace(/\s*[\[(]official (?:music )?(?:video|audio)[\])]\s*$/i, '');
    const credits = [[byline(video.author?.name), title]];
    const pair = title.match(/^(.+?)\s+[-–—]\s+(.+)$/);
    if (pair) credits.push([pair[1], pair[2]], [pair[2], pair[1]]);
    for (const [artist, title] of credits) {
      tracks.push({ source: 'yt', id: video.id, artist, title, image: artwork(video.thumbnails),
        duration: Math.round(video.duration.seconds) });
    }
  }
  return tracks;
}

export function readWords(contents) {
  const data = contents?.elementRenderer?.newElement?.type?.componentType?.model;
  const timed = data?.timedLyricsModel?.lyricsData?.timedLyricsData ?? contents?.timedLyricsModel?.lyricsData?.timedLyricsData;
  const lines = timed?.map(line => [Number(line.cueRange?.startTimeMilliseconds) / 1000, line.lyricLine])
    .filter(([time, text]) => Number.isFinite(time) && time >= 0 && typeof text === 'string');
  if (lines?.length) return { source: 'YouTube Music', lines };
  const description = contents?.sectionListRenderer?.contents?.[0]?.musicDescriptionShelfRenderer?.description;
  const text = description?.runs?.map(run => run.text).join('') || description?.simpleText;
  return text ? { source: 'YouTube Music', text } : {};
}

export async function youtubeWords(video, client) {
  if (!videoId.test(video)) return {};
  const { actions } = client ?? await youtube();
  const { data } = await actions.execute('/next', { videoId: video, client: 'YTMUSIC' });
  const tabs = data.contents?.singleColumnMusicWatchNextResultsRenderer?.tabbedRenderer?.watchNextTabbedResultsRenderer?.tabs;
  const endpoints = tabs?.map(item => item.tabRenderer?.endpoint?.browseEndpoint);
  const endpoint = endpoints?.find(row => row?.browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig
    ?.pageType === 'MUSIC_PAGE_TYPE_TRACK_LYRICS');
  if (!endpoint?.browseId) return {};
  const response = await actions.execute('/browse', { browseId: endpoint.browseId, client: 'YTMUSIC' });
  return readWords(response.data.contents);
}

export async function youtubeStream(id, quality, client) {
  if (!videoId.test(id)) throw Error('track');
  const info = await (client ?? await youtube()).getBasicInfo(id);
  const status = info.playability_status;
  if (status?.status && status.status !== 'OK') throw Error(status.status + ' ' + (status.reason ?? ''));
  if (info.basic_info?.is_live || info.basic_info?.id !== id) throw Error('unavailable');
  const formats = (info.streaming_data?.adaptive_formats ?? []).filter(f =>
    f.has_audio && !f.has_video && !f.drm_families?.length && !f.drm_track_type && !f.signature_cipher &&
    !f.cipher && httpsOn(f.url, 'googlevideo.com') && /^audio\/(?:mp4|webm)/.test(f.mime_type));
  const order = f => quality === '64' || quality === '96'
    ? Math.abs(f.bitrate - Number(quality) * 1000) : -f.bitrate;
  const selected = formats.sort((a, b) => order(a) - order(b))[0];
  if (!selected) throw Error('unavailable');
  return { url: selected.url, ext: selected.mime_type.startsWith('audio/mp4') ? 'm4a' : 'webm',
    duration: info.basic_info.duration };
}
