import assert from 'node:assert/strict';
import test from 'node:test';
import { audius, audiusStream, bandcamp, bandcampStream } from '../catalog/other.mjs';

const bc = {
  id: 123, type: 't', name: 'Song', band_name: 'Band',
  item_url_path: 'https://test-band.bandcamp.com/track/first',
  img: 'https://f4.bcbits.com/img/cover.jpg',
};
const track = { id: '123', url: bc.item_url_path };
const stream = 'https://test.bcbits.com/audio.mp3?x=1&y=2';
const au = {
  id: 'abc123', title: 'Song', user: { name: 'Artist' }, duration: 133,
  is_streamable: true, artwork: { '480x480': 'https://cdn.audius.co/image' }, permalink: '/artist/song',
};

function page(...trackinfo) {
  const data = JSON.stringify({ trackinfo }).replaceAll('&', '&amp;').replaceAll('"', '&quot;');
  return new Response('<script data-tralbum="' + data + '"></script>');
}

test('Bandcamp запрашивает треки и отбрасывает альбомы, приватные результаты и неверные ссылки', async t => {
  const results = [
    null, { ...bc, type: 'a' }, { ...bc, id: 'bad' }, { ...bc, is_private: true },
    { ...bc, item_url_path: 'https://other.example/track/first' }, bc,
    { ...bc, id: '124', img: 'http://f4.bcbits.com/img/x', item_url_path: 'https://test.bandcamp.com/track/песня/' },
  ];
  t.mock.method(globalThis, 'fetch', async (url, options) => {
    assert.equal(url, 'https://bandcamp.com/api/bcsearch_public_api/1/autocomplete_elastic');
    assert.equal(options.method, 'POST');
    assert.equal(options.headers.get('content-type'), 'application/json');
    assert.deepEqual(JSON.parse(options.body), { search_text: 'Band Song', search_filter: 't', full_page: true });
    return Response.json({ auto: { results } });
  });
  const rows = await bandcamp('Band Song');
  assert.equal(rows.length, 2);
  assert.deepEqual(rows[0], {
    source: 'bc', id: '123', artist: 'Band', title: 'Song', image: bc.img, url: bc.item_url_path, duration: 0,
  });
  assert.equal(rows[1].image, '');
});

test('Bandcamp читает метаданные нужной записи и декодирует HTML, не загружая аудио', async t => {
  const network = t.mock.method(globalThis, 'fetch', async (url, options) => {
    assert.equal(url, track.url);
    assert.equal(options.redirect, 'error');
    return page(
      { track_id: 1, file: { 'mp3-128': 'https://other.bcbits.com/a' } },
      { track_id: 123, duration: 82.4, file: { 'mp3-128': stream } },
    );
  });
  assert.deepEqual(await bandcampStream(track), { url: stream, ext: 'mp3', duration: 82 });
  assert.equal((await bandcampStream({ ...track, duration: 81 })).duration, 81);
  assert.equal(network.mock.callCount(), 2);
});

test('Bandcamp проверяет ссылки и ID до запроса страницы', async t => {
  const network = t.mock.method(globalThis, 'fetch', assert.fail);
  for (const url of [
    'http://test.bandcamp.com/track/first', 'https://test.bandcamp.com:88/track/first',
    'https://test.bandcamp.com@outside.test/track/first', 'https://test.bandcamp.com/track/../artist',
    'https://test.bandcamp.com/album/album', 'https://bandcamp.com/track/song',
    'https://test.bandcamp.com.invalid/track/first',
  ]) await assert.rejects(bandcampStream({ ...track, url }), /track/);
  for (const id of ['', 'x', '../file', '1'.repeat(21)]) {
    await assert.rejects(bandcampStream({ ...track, id }), /track/);
  }
  await assert.rejects(bandcampStream({ ...track, is_private: true }), /stream/);
  assert.equal(network.mock.callCount(), 0);
});

test('Bandcamp не подменяет закрытую запись чужой и не принимает посторонние хосты', async t => {
  const replies = [
    new Response('<html/>'), new Response('<script data-tralbum="invalid"></script>'),
    page({ track_id: 1, file: { 'mp3-128': stream } }),
    page({ track_id: 123, file: null }),
    page({ track_id: 123, is_streamable: false, file: { 'mp3-128': stream } }),
    ...['https://bcbits.com/song', 'https://f4.bcbits.com.example/song', 'http://f4.bcbits.com/song',
      'https://x@f4.bcbits.com/song', 'https://f4.bcbits.com:8080/song',
    ].map(url => page({ track_id: 123, file: { 'mp3-128': url } })),
  ];
  t.mock.method(globalThis, 'fetch', async () => replies.shift());
  const count = replies.length;
  for (let i = 0; i < count; i++) await assert.rejects(bandcampStream(track), /stream/);
  assert.equal(replies.length, 0);
});

test('Audius отфильтровывает закрытые треки, каверы и ремиксы для автоматического подбора', async t => {
  const data = [
    null, { ...au, is_stream_gated: true }, { ...au, tags: 'house,cover' }, { ...au, tags: 'ремикс,live' },
    { ...au, is_streamable: false }, { ...au, is_unlisted: true }, { ...au, duration: 0 },
    { ...au, remix_of: { tracks: [{ id: 'another' }] } }, { ...au, id: 'abc/def' }, au,
    { ...au, id: 'second', permalink: '//outside.test/song', artwork: { '480x480': 'https://outside.test/a' } },
  ];
  t.mock.method(globalThis, 'fetch', async url => {
    const endpoint = new URL(url);
    assert.equal(endpoint.origin + endpoint.pathname, 'https://api.audius.co/v1/tracks/search');
    assert.equal(endpoint.searchParams.get('query'), 'А & Б');
    assert.equal(endpoint.searchParams.get('limit'), '32');
    return Response.json({ data });
  });
  const rows = await audius('А & Б');
  assert.deepEqual(rows.map(row => row.id), ['abc123', 'second']);
  assert.equal(rows[0].image, au.artwork['480x480']);
  assert.equal(rows[0].url, 'https://audius.co/artist/song');
  assert.equal(rows[1].image, '');
  assert.equal(rows[1].url, 'https://audius.co/tracks/second');
});

test('Audius формирует ссылку только для публичной записи с корректным ID', async t => {
  const network = t.mock.method(globalThis, 'fetch', assert.fail);
  assert.deepEqual(await audiusStream({ id: 'abc', duration: 123 }), {
    url: 'https://api.audius.co/v1/tracks/abc/stream', duration: 123, ext: 'mp3',
  });
  for (const id of ['../id', 'x?a=b', '', undefined, 'a'.repeat(65)]) {
    await assert.rejects(audiusStream({ id }), /track/);
  }
  await assert.rejects(audiusStream({ ...au, is_stream_gated: true }), /stream/);
  await assert.rejects(audiusStream({ ...au, is_streamable: false }), /stream/);
  assert.equal(network.mock.callCount(), 0);
});
