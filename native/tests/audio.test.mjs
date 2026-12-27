import assert from 'node:assert/strict';
import test from 'node:test';
import { execFileSync } from 'node:child_process';
import { mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { checkDuration, fetchAudio, publishOnce, withWorkspace } from '../audio/cache.mjs';
import { saveStream, segments } from '../audio/stream.mjs';

async function temporary(t) {
  const directory = await mkdtemp(join(tmpdir(), 'kiz-audio-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  return directory;
}

const base = 'https://cf.sndcdn.com/song/playlist.m3u8';
const list = '#EXTM3U\n#EXTINF:2,\na.mp3\n#EXTINF:2,\nb.mp3\n#EXT-X-ENDLIST';

test('сегменты одного потока сохраняют порядок, закрытые и посторонние источники отбрасываются', async t => {
  const root = await temporary(t);
  const target = join(root, 'data');
  const get = async url => new Response(url === base ? list : url.endsWith('a.mp3') ? 'a' : 'b');
  await saveStream({ url: base, hls: true }, target, { get });
  assert.equal(await readFile(target, 'utf8'), 'ab');
  for (const extra of ['#EXT-X-KEY:METHOD=AES-128', 'https://evil.example/part', '#EXT-X-BYTERANGE:123', '#EXT-X-GAP']) {
    assert.throws(() => segments(list.replace('a.mp3', extra), base), /stream/);
  }
  assert.throws(() => segments(list.replace('#EXT-X-ENDLIST', ''), base), /stream/);
});

test('пустой, слишком большой и оборванный поток не публикуется', async t => {
  const root = await temporary(t);
  const stream = (body, type = 'audio/mpeg') => new Response(body, { headers: { 'content-type': type } });
  for (const [response, error] of [
    [stream('a', 'text/html'), /audio/], [stream(''), /empty/], [stream('12345'), /size/],
    [stream(new ReadableStream({ start(c) { c.enqueue(Buffer.of(1)); c.error(Error('broken')); } })), /broken/],
  ]) {
    await assert.rejects(withWorkspace(root, tmp =>
      saveStream({ url: base }, join(tmp, 'raw'), { limit: 4, get: async () => response })), error);
    assert.deepEqual(await readdir(root), []);
  }
  const path = join(root, 'complete');
  await saveStream({ url: base }, path, { limit: 4, get: async () => stream('1234') });
  assert.equal(await readFile(path, 'utf8'), '1234');
});

test('отмена записи не оставляет временные файлы', async t => {
  const root = await temporary(t);
  const controller = new AbortController();
  const get = async () => {
    controller.abort(Error('cancelled'));
    return new Response('123', { headers: { 'content-type': 'audio/mpeg' } });
  };
  await assert.rejects(withWorkspace(root, tmp =>
    saveStream({ url: base }, join(tmp, 'raw'), { get, signal: controller.signal })), /cancelled/);
  assert.deepEqual(await readdir(root), []);
});

test('отклоняем превью и крупную ошибку длительности до добавления в кэш', () => {
  assert.throws(() => checkDuration(30, 185), /preview/);
  assert.throws(() => checkDuration(123, 145), /duration/);
  assert.throws(() => checkDuration(0, 0), /duration/);
  assert.doesNotThrow(() => checkDuration(122, 123));
});

test('FFmpeg проверяет длительность и конвертирует только новый файл, повтор работает без сети', async t => {
  const directory = await temporary(t);
  const input = join(directory, 'silent.mp3');
  execFileSync('ffmpeg', ['-nostdin', '-v', 'error', '-f', 'lavfi', '-i', 'anullsrc=r=44100:cl=mono',
    '-t', '1', '-codec:a', 'libmp3lame', input], { windowsHide: true });
  const url = 'data:audio/mpeg;base64,' + (await readFile(input)).toString('base64');
  const source = async () => ({ ext: 'mp3', url });
  const track = { source: 'sc', id: '123', duration: 1 };
  const path = await fetchAudio(track, '96', source, { directory });
  assert.equal(path, join(directory, 'sc-123.m4a'));
  assert.equal(await fetchAudio(track, '96', () => assert.fail('network'), { directory }), path);
  await assert.rejects(fetchAudio({ ...track, id: '456', duration: 170 }, 'best', source, { directory }), /preview/);
  assert.deepEqual((await readdir(directory)).sort(), ['sc-123.m4a', 'silent.mp3']);
  await assert.rejects(fetchAudio({ ...track, id: '../oops' }, 'best', source, { directory }), /track/);
});

test('два параллельных запроса не перезаписывают уже готовый файл', async t => {
  const directory = await temporary(t);
  const target = join(directory, 'saved.m4a');
  const write = data => withWorkspace(directory, async tmp => {
    const file = join(tmp, 'ready.m4a');
    await writeFile(file, data);
    await publishOnce(file, target);
  });
  await Promise.all([write('first'), write('second')]);
  const saved = await readFile(target, 'utf8');
  assert.ok(['first', 'second'].includes(saved));
  await write('late');
  assert.equal(await readFile(target, 'utf8'), saved);
  assert.deepEqual(await readdir(directory), ['saved.m4a']);
  await writeFile(target, '');
  await write('restored');
  assert.equal(await readFile(target, 'utf8'), 'restored');
});

test('при обрыве повторная запись через IPv4 начинается с пустого файла', async t => {
  const root = await temporary(t);
  const target = join(root, 'raw');
  const calls = [];
  const get = async (_, { ipv4 }) => {
    calls.push(ipv4);
    const headers = { 'content-type': 'audio/mpeg' };
    if (ipv4) return new Response('123', { headers });
    return new Response(new ReadableStream({
      start(controller) { controller.enqueue(Buffer.from('obsolete')); },
      pull(controller) { controller.error(Error('ECONNRESET')); },
    }), { headers });
  };
  await saveStream({ url: base }, target, { get });
  assert.equal(await readFile(target, 'utf8'), '123');
  assert.deepEqual(calls, [false, true]);
});
