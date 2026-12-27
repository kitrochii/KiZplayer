import { metadataCache } from '../catalog/cache.mjs';
import { matchImport } from '../catalog/records.mjs';
import { lookup } from '../catalog/providers.mjs';
import { youtubeUploads } from '../catalog/youtube.mjs';

function valid(source, row) {
  return row?.source === source && typeof row.id === 'string' && typeof row.artist === 'string' &&
    typeof row.title === 'string' && Number.isFinite(row.duration);
}

export async function* candidateBatches(source, query, kind, search, directory) {
  const cache = directory && ['yt', 'au'].includes(source) && !query.includes('://')
    ? metadataCache(directory, '.candidates-', [source, kind, query, process.env.KIZ_HTTP_PORT])
    : undefined;
  const previous = await cache?.read(90);
  if (previous?.rows.every(row => valid(source, row))) yield previous.rows;
  const rows = await search(source, query);
  if (cache && rows.length) {
    await cache.save(rows.slice(0, 40).map(({ id, source, artist, title, duration }) =>
      ({ id, source, artist, title, duration })));
  }
  yield rows;
}

export async function* candidates(source, context, done, failed) {
  const { track, row, auto, preferred, directory, search = lookup, uploads = youtubeUploads } = context;
  const query = row.artist + ' ' + row.title;
  const searches = new Map();
  const includeUploads = source === 'yt' && auto;
  if (source !== track.source || source === 'sc') {
    searches.set('catalog', (provider, text) => search(provider, text, { catalogOnly: includeUploads }));
  }
  if (includeUploads) searches.set('uploads', (_, q) => uploads(q));
  for (const [kind, request] of searches) {
    if (done()) return;
    try {
      for await (const items of candidateBatches(source, query, kind, request, directory)) {
        if (done()) return;
        const ranked = [];
        for (const item of items) {
          if (item.source !== source) continue;
          const score = matchImport(row, item);
          if (score) ranked.push({ item, score: preferred === source + ':' + item.id ? 2 : score });
        }
        ranked.sort((a, b) => b.score - a.score);
        for (const { item } of ranked) {
          if (done()) return;
          yield { ...item, duration: row.duration || item.duration || 0 };
        }
        if (done()) return;
      }
    } catch (error) {
      failed(error, true);
    }
  }
}
