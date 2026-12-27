import { json } from 'node:stream/consumers';
import { pathToFileURL } from 'node:url';
import { reason } from './catalog/errors.mjs';

const actions = new Map([['search', 'yt'], ['sc-search', 'sc'], ['bandcamp', 'bc']]);

export async function media(action, data, partial) {
  const { configureNetwork } = await import('./catalog/http.mjs');
  configureNetwork();
  if (action === 'spotify-track') {
    const { spotifyTrack } = await import('./import/spotify.mjs');
    const track = await spotifyTrack(data.query);
    return track ? [track] : [];
  }
  if (action === 'lyrics' || action === 'lyric-search') {
    const { lyrics, lyricSearch } = await import('./lyrics/index.mjs');
    const { video, title, artist, duration, previous } = data;
    return action === 'lyrics' ? lyrics(video, title, artist, duration, previous)
      : lyricSearch(title, artist, duration);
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

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const emit = value => process.stdout.write(JSON.stringify(value) + '\n');
  try {
    emit(await media(process.argv[2], await json(process.stdin), rows => emit({ partial: rows })));
  } catch (error) {
    emit({ error: reason(error) });
  }
}
