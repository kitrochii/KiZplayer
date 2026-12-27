import assert from 'node:assert/strict';
import test from 'node:test';
import { musicSearch, readWords, youtube, youtubePlaylist, youtubeStream, youtubeUploads } from '../catalog/youtube.mjs';

const item = {
  id: 'A1234567890', title: 'Track', artists: [{ name: 'Artist' }], duration: { seconds: 123 },
  thumbnails: [{ width: 400, url: 'https://example.org/i=w400-h400' }, { width: 50, url: 'https://example.org/s' }],
};

test('локальная инициализация клиента без загрузки внешнего проигрывателя', async () => {
  const client = await youtube();
  assert.equal(await youtube(), client);
  assert.equal(client.session.player, undefined);
  assert.equal(typeof client.music.getPlaylist, 'function');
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
