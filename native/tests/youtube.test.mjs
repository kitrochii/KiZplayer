import assert from 'node:assert/strict';
import test from 'node:test';
import { createClient, musicSearch, readWords, youtube, youtubePlaylist, youtubeStream, youtubeUploads } from '../catalog/youtube.mjs';
import { preview } from '../import/match.mjs';

const item = {
  id: 'A1234567890', title: 'Track', artists: [{ name: 'Artist' }], duration: { seconds: 123 },
  thumbnails: [{ width: 400, url: 'https://example.org/i=w400-h400' }, { width: 50, url: 'https://example.org/s' }],
};

const column = runs => ({ musicResponsiveListItemFlexColumnRenderer: { text: { runs } } });
const continuations = [{ nextContinuationData: { continuation: 'next' } }];
const grey = { displayPolicy: 'MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT' };

function renderer(videoId, flags) {
  const watchEndpoint = { videoId, watchEndpointMusicSupportedConfigs: {
    watchEndpointMusicConfig: { musicVideoType: 'MUSIC_VIDEO_TYPE_ATV' },
  } };
  return { musicResponsiveListItemRenderer: {
    playlistItemData: { videoId }, navigationEndpoint: { watchEndpoint }, ...flags,
    flexColumns: [
      column([{ text: 'Track', navigationEndpoint: { watchEndpoint } }]),
      column([{ text: 'Artist', navigationEndpoint: { browseEndpoint: { browseId: 'UC123' } } }, { text: '2:03' }]),
    ],
  } };
}

function clientWithPages(...pages) {
  return createClient(async () => {
    assert.ok(pages.length);
    return Response.json(pages.shift());
  });
}

test('локальная инициализация клиента без загрузки внешнего проигрывателя', async () => {
  const client = await youtube();
  assert.equal(await youtube(), client);
  assert.equal(client.session.player, undefined);
  assert.equal(typeof client.music.getPlaylist, 'function');
});

test('парсер плейлиста сохраняет позиции недоступных записей и повторы на разных страницах', async () => {
  const first = renderer(item.id), last = renderer('D1234567890');
  const hidden = { musicResponsiveListItemRenderer: { ...grey, flexColumns: [column([{ text: 'Gone' }])] } };
  const client = await clientWithPages(
    { contents: { musicPlaylistShelfRenderer: { contents: [first, renderer('B1234567890', grey)], continuations } } },
    { continuationContents: { musicPlaylistShelfContinuation: {
      contents: [renderer('C1234567890', { isAvailable: false }), last, first, hidden],
    } } },
  );
  const result = await youtubePlaylist('PLdemo', { client });
  assert.deepEqual(result.rows.map(row => row.direct?.id),
    [item.id, undefined, undefined, 'D1234567890', item.id, undefined]);
  const empty = async () => [];
  const { tracks, missing } = await preview(result, () => {}, { youtube: empty, soundcloud: empty });
  assert.deepEqual(tracks.map(track => track.id), [item.id, 'D1234567890', item.id]);
  assert.deepEqual(missing, [[1, 'Artist — Track', 123], [2, 'Artist — Track', 123], [5, 'Gone', 0]]);
});

test('поиск продолжает чтение после страницы без доступных песен', async () => {
  const contents = [renderer('B1234567890', grey), renderer('C1234567890', { isAvailable: false })];
  const sectionListRenderer = { contents: [{ musicShelfRenderer: { contents, continuations } }] };
  const tabs = [{ tabRenderer: { selected: true, content: { sectionListRenderer } } }];
  const client = await clientWithPages(
    { contents: { tabbedSearchResultsRenderer: { tabs } } },
    { continuationContents: { musicShelfContinuation: { contents: [renderer(item.id), renderer(item.id)] } } },
  );
  assert.deepEqual((await musicSearch('query', 20, client)).map(track => track.id), [item.id]);
});

test('продолжения поиска объединяются только до лимита, недоступные треки отбрасываются', async () => {
  const client = { music: { search: async (q, { type }) => {
    assert.equal(type, 'song');
    return {
      contents: [{ contents: [item, { ...item, id: 'B1234567890', is_available: false }] }],
      has_continuation: true,
      getContinuation: async () => ({ contents: { contents: [item, { ...item, id: 'C1234567890' }] } }),
    };
  } } };
  const tracks = await musicSearch('query', 2, client);
  assert.deepEqual(tracks.map(track => track.id), [item.id, 'C1234567890']);
  assert.equal(tracks[0].image, 'https://example.org/i=w480-h480');
  assert.equal(tracks[0].duration, 123);
});

test('плейлист сохраняет порядок, повторы и строки без прямого ID', async () => {
  const client = { music: { getPlaylist: async () => ({
    header: { title: 'Mix' }, items: [item, { ...item, id: undefined }], has_continuation: true,
    getContinuation: async () => ({ items: [item] }),
  }) } };
  const { name, rows } = await youtubePlaylist('PLdemo', { client });
  assert.equal(name, 'Mix');
  assert.deepEqual(rows.map(row => row.direct?.id), [item.id, undefined, item.id]);
  assert.equal((await musicSearch('https://music.youtube.com/playlist?list=PLdemo', 1, client)).length, 2);
});

test('поиск видео сохраняет разные варианты подписи для подбора и исключает эфиры', async () => {
  const video = { ...item, title: 'Singer — Song (Official Audio)', author: { name: 'Author - Topic' } };
  const rows = await youtubeUploads('q', { search: async () => ({ videos: [{ ...video, is_live: true }, video] }) });
  assert.deepEqual(rows.map(({ artist, title }) => [artist, title]),
    [['Author', 'Singer — Song'], ['Singer', 'Song'], ['Song', 'Singer']]);
});

test('поддерживаются и готовые строки с таймингами, и обычный текст', () => {
  const timedLyricsData = [{ cueRange: { startTimeMilliseconds: '2100' }, lyricLine: 'тест' }];
  assert.deepEqual(readWords({ timedLyricsModel: { lyricsData: { timedLyricsData } } }).lines, [[2.1, 'тест']]);
  const description = { runs: [{ text: 'пример' }] };
  assert.equal(readWords({ sectionListRenderer: { contents: [{ musicDescriptionShelfRenderer: { description } }] } }).text, 'пример');
  assert.deepEqual(readWords({}), {});
});

test('принимается только открытая аудиодорожка для запрошенного ID', async () => {
  const track = { has_audio: true, url: 'https://cdn.googlevideo.com/test', mime_type: 'audio/mp4', bitrate: 128000 };
  const formats = [{ ...track, drm_families: ['protected'] }, { ...track, signature_cipher: 'protected' },
    { ...track, url: 'https://googlevideo.com.evil/file' }, { ...track, has_video: true }];
  const info = { basic_info: { id: item.id, duration: 123 }, streaming_data: { adaptive_formats: formats } };
  const client = { getBasicInfo: async () => info };
  await assert.rejects(youtubeStream(item.id, 'best', client), /unavailable/);
  formats.push(track);
  assert.deepEqual(await youtubeStream(item.id, 'best', client), { url: track.url, ext: 'm4a', duration: 123 });
  info.basic_info.id = 'B1234567890';
  await assert.rejects(youtubeStream(item.id, 'best', client), /unavailable/);
});
