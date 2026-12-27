import { createInterface } from 'node:readline';
import { json } from 'node:stream/consumers';
import { pathToFileURL } from 'node:url';
import { reason } from './catalog/errors.mjs';

const actions = new Map([['search', 'yt'], ['sc-search', 'sc'], ['bandcamp', 'bc']]);

export async function media(action, data, partial) {
  const { configureNetwork } = await import('./catalog/http.mjs');
  configureNetwork();
  if (action === 'youtube-lyrics') return youtubeLyrics(data, partial);
  if (action === 'spotify-track') {
    const { spotifyTrack } = await import('./import/spotify.mjs');
    const track = await spotifyTrack(data.query);
    return track ? [track] : [];
  }
  if (action === 'resolve') {
    const { resolveTrack } = await import('./audio/resolve.mjs');
    const { track, quality, fallback, recording } = data;
    if (typeof track?.id !== 'string' || !/^[\w-]{1,100}$/.test(track.id) ||
        !['best', '64', '96'].includes(quality)) throw Error('track');
    return resolveTrack({ ...track, recording }, quality, fallback);
  }
  const { lookup, probe } = await import('./catalog/providers.mjs');
  if (action === 'probe') return probe();
  const { search, searchPreferred } = await import('./catalog/search.mjs');
  if (actions.has(action)) return searchPreferred(actions.get(action), data.query, lookup, partial, data.fallback);
  if (action === 'combined-live') return search(data.query, lookup, partial);
  if (action === 'combined') return search(data.query, lookup);
  throw Error('action');
}

async function youtubeLyrics(input, emit) {
  const { musicSearch, youtubeWords } = await import('./catalog/youtube.mjs');
  for await (const line of createInterface({ input, crlfDelay: Infinity })) {
    try {
      const { video, query } = JSON.parse(line);
      if (typeof video === 'string') emit(await youtubeWords(video));
      else if (query?.trim()) emit(await musicSearch(query, 8));
      else emit([]);
    } catch (error) {
      if (reason(error) === 'missing') throw error;
      emit({});
    }
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const emit = value => process.stdout.write(JSON.stringify(value) + '\n');
  try {
    const action = process.argv[2];
    if (action === 'youtube-lyrics') await media(action, process.stdin, emit);
    else emit(await media(action, await json(process.stdin), rows => emit({ partial: rows })));
  } catch (error) {
    emit({ error: reason(error) });
  }
}
