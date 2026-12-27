import assert from 'node:assert/strict';
import test from 'node:test';
import { readSpotify, spotifyTrack } from '../import/spotify.mjs';

const key = 'a'.repeat(22);
const uri = 'spotify:playlist:' + key;
const page = entity => '<script id="__NEXT_DATA__">' +
  JSON.stringify({ props: { pageProps: { state: { data: { entity } } } } }) + '</script>';

test('ссылка на композицию и URI получают метаданные без запуска браузера', async () => {
  const options = {
    get: async url => {
      assert.equal(url, 'https://open.spotify.com/embed/track/' + key);
      return page({ title: 'Song', artists: [{ name: 'A' }, { name: 'Б' }], duration: 159000 });
    },
    full: assert.fail,
  };
  const expected = { artist: 'A, Б', title: 'Song', source: 'sp', duration: 159, id: key, image: '' };
  assert.deepEqual(await spotifyTrack('https://open.spotify.com/intl-ru/track/' + key + '?si=x', options), expected);
  const { name, rows } = await readSpotify('spotify:track:' + key, undefined, options);
  assert.equal(name, 'Song');
  assert.deepEqual(rows[0].direct, expected);
  assert.equal(await spotifyTrack(uri, options), undefined);
  await assert.rejects(spotifyTrack('spotify:track:' + key, { get: async () => page({}) }), /spotify/);
});

test('некорректный адрес отвергается до запроса', async () => {
  for (const link of [
    'spotify:playlist:xxx', 'file:///playlist/' + key, 'https://not.spotify.com/playlist/' + key,
    'https://open.spotify.com@outside.test/playlist/' + key, 'https://open.spotify.com/%ff/playlist/' + key,
  ]) {
    await assert.rejects(readSpotify(link, undefined, { get: assert.fail, full: assert.fail }), /link/);
  }
});

test('короткий список читается из встроенных метаданных по ссылке или URI', async () => {
  const options = {
    get: async url => {
      assert.equal(url, 'https://open.spotify.com/embed/playlist/' + key);
      return page({ name: 'list', trackList: [
        { title: 'Song', subtitle: 'A\u00a0Б', duration: 81000, uri: 'spotify:track:' + key },
      ] });
    },
    full: assert.fail,
  };
  for (const link of [uri, 'https://open.spotify.com/intl-ru/playlist/' + key + '?si=abc',
    'https://play.spotify.com/user/artist/playlist/' + key, 'https://open.spotify.com/embed/playlist/' + key]) {
    const { name, rows } = await readSpotify(link, undefined, options);
    assert.equal(name, 'list');
    assert.equal(rows[0].direct.id, key);
    assert.equal(rows[0].direct.duration, 81);
    assert.equal(rows[0].direct.artist, 'A Б');
  }
});

test('ID без URI совместимы со старыми ключами для целых и дробных секунд', async () => {
  const trackList = [
    { title: 'One, Two', subtitle: 'Artist', duration: 123400 },
    { title: 'Song', subtitle: 'Singer', duration: 12000 },
    { title: 'Song', subtitle: 'Singer' },
    { title: 'Song', subtitle: 'Singer', duration: 12500 },
    { title: 'Song', subtitle: 'Singer', duration: 13500 },
  ];
  const { rows } = await readSpotify(uri, undefined, { get: async () => page({ trackList }), full: assert.fail });
  assert.equal(rows[0].direct.id, '466b7b2196b618e2076fa1d8d49a5534');
  assert.equal(rows[1].direct.id, '04cb5ad413de7a9691eefd2b3c34cae6');
  assert.equal(rows[2].direct.id, 'dbce38e00b879cc8d01b2d90e9e64d24');
  assert.equal(rows[3].duration, 12);
  assert.equal(rows[4].duration, 14);
});

test('полный список сохраняет порядок, повторы и пропуски после лимита превью', async () => {
  const trackList = Array(100).fill({ title: 'Song', subtitle: 'Artist' });
  const tracks = Array.from({ length: 1001 }, (_, i) => ({ title: String(i % 77), artist: 'А, Б' }));
  tracks[0].image = 'https://i.scdn.co/image/cover';
  tracks[1].image = 'https://outside.test/cover';
  tracks[500] = null;
  const { name, rows } = await readSpotify(uri, undefined, {
    get: async () => page({ trackList }),
    full: async id => {
      assert.equal(id, key);
      return { name: 'list', tracks };
    },
  });
  assert.equal(name, 'list');
  assert.deepEqual(rows.map(row => row.title), tracks.map(track => track?.title || ''));
  assert.equal(rows[500].direct, undefined);
  assert.equal(rows[0].direct.image, tracks[0].image);
  assert.equal(rows[1].direct.image, '');
  assert.equal(rows[0].direct.id, rows[77].direct.id);
});

test('обрыв или неполный ответ превью включает чтение полного списка', async () => {
  for (const get of [async () => { throw Error('timeout'); }, async () => '<html/>',
    async () => page({ trackList: [null] })]) {
    const { rows } = await readSpotify(uri, undefined, {
      get, full: async () => ({ name: 'list', tracks: [{ title: 'Song', artist: 'A' }] }),
    });
    assert.equal(rows[0].direct.source, 'sp');
  }
});
