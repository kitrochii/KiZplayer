import { createWriteStream } from 'node:fs';
import { pipeline } from 'node:stream/promises';
import { bytes, httpsOn, request, retryNetwork } from '../catalog/http.mjs';

export const maxAudioBytes = 120_000_000;

export function segments(manifest, base) {
  const lines = manifest.trim().split(/\r?\n/).map(line => line.trim());
  if (lines[0] !== '#EXTM3U' || !lines.includes('#EXT-X-ENDLIST')) throw Error('stream');
  const chunks = [];
  for (const line of lines) {
    if (!line || line === '#EXT-X-KEY:METHOD=NONE') continue;
    if (/^#EXT-X-(?:KEY|SESSION-KEY|STREAM-INF|BYTERANGE|DISCONTINUITY|GAP):?/.test(line)) throw Error('stream');
    const init = /^#EXT-X-MAP:URI="([^"]+)"$/.exec(line);
    if (!init && line.startsWith('#')) continue;
    const url = new URL(init?.[1] ?? line, base);
    if (!httpsOn(url, 'sndcdn.com') || chunks.length >= 1800) throw Error('stream');
    chunks.push(url.href);
  }
  if (!chunks.length) throw Error('empty');
  return chunks;
}

async function* hls(source, get, signal) {
  const manifest = await retryNetwork(async ipv4 => {
    const playlist = await get(source.url, { signal, ipv4, redirect: 'error' });
    return bytes(playlist, 2_000_000);
  });
  const urls = segments(manifest.toString('utf8'), source.url);
  const fragment = url => retryNetwork(async ipv4 => {
    const response = await get(url, { signal, ipv4, redirect: 'error' });
    const data = await bytes(response, 8_000_000);
    if (!data.length) throw Error('empty');
    return data;
  });
  for (let i = 0; i < urls.length; i += 4) {
    const batch = await Promise.all(urls.slice(i, i + 4).map(fragment));
    yield* batch;
  }
}

async function* direct(source, get, signal, limit) {
  const response = await get(source.url, { timeout: 55000, signal });
  if (!response.headers.get('content-type')?.toLowerCase().startsWith('audio/')) {
    await response.body?.cancel();
    throw Error('audio');
  }
  if (+response.headers.get('content-length') > limit) {
    await response.body?.cancel();
    throw Error('size');
  }
  if (response.body) yield* response.body;
}

export async function saveStream(source, path, { signal, get = request, limit = maxAudioBytes } = {}) {
  const stop = new AbortController();
  const signals = [stop.signal, AbortSignal.timeout(60000)];
  if (signal) signals.push(signal);
  const active = AbortSignal.any(signals);
  async function* bounded(stream) {
    let size = 0;
    for await (const chunk of stream) {
      size += chunk.length;
      if (size > limit) throw Error('size');
      yield chunk;
    }
    if (!size) throw Error('empty');
  }
  const write = (stream, flags = 'wx') =>
    pipeline(bounded(stream), createWriteStream(path, { flags }), { signal: active });
  try {
    if (source.hls) {
      await write(hls(source, get, active));
    } else {
      await retryNetwork(ipv4 => {
        active.throwIfAborted();
        const read = (url, opts) => get(url, { ...opts, ipv4 });
        return write(direct(source, read, active, limit), ipv4 ? 'w' : 'wx');
      });
    }
  } catch (error) {
    throw active.aborted ? active.reason : error;
  } finally {
    stop.abort();
  }
}
