import { pathToFileURL } from 'node:url';
import { reason } from './catalog/errors.mjs';

const actions = new Map([['search', 'yt'], ['sc-search', 'sc'], ['bandcamp', 'bc']]);

export async function media([action, key, option, argument, value, previous], partial) {
  const { configureNetwork } = await import('./catalog/http.mjs');
  configureNetwork();
  if (action === 'spotify-track') {
    const { spotifyTrack } = await import('./import/spotify.mjs');
    const track = await spotifyTrack(key);
    return track ? [track] : [];
  }
  if (action === 'lyrics' || action === 'lyric-search') {
    const { lyrics, lyricSearch } = await import('./lyrics/index.mjs');
    return action === 'lyrics' ? lyrics(key, option, argument, Number(value), previous)
      : lyricSearch(key, option, Number(argument));
  }
  if (action === 'resolve') {
    const { resolveTrack } = await import('./audio/resolve.mjs');
    const track = JSON.parse(key);
    if (!track || !/^[\w-]{1,100}$/.test(track.id) || !['best', '64', '96'].includes(option)) throw Error('track');
    track.recording = value || '';
    return resolveTrack(track, option, argument === 'auto');
  }
  const { lookup, probe } = await import('./catalog/providers.mjs');
  if (action === 'probe') return probe();
  const { search, searchPreferred } = await import('./catalog/search.mjs');
  if (actions.has(action)) return searchPreferred(actions.get(action), key, lookup, partial, option === '--fallback');
  if (action === 'combined-live') return search(key, lookup, partial, option);
  if (action === 'combined') return search(key, lookup);
  throw Error('action');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const emit = value => process.stdout.write(JSON.stringify(value) + '\n');
  try {
    emit(await media(process.argv.slice(2), rows => emit({ partial: rows })));
  } catch (error) {
    emit({ error: reason(error) });
  }
}
