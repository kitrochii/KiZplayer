import { createHash } from 'node:crypto';
import { open } from 'node:fs/promises';

async function fetchArchive(url, request, signal) {
  let next = new URL(url);
  for (let i = 0; i <= 6; i++) {
    if (next.protocol !== 'https:' || next.username || next.password) throw Error('transport');
    const headers = { 'User-Agent': 'KiZplayer' };
    const response = await request(next.href, { headers, signal, redirect: 'manual' });
    if (response.status === 200 && response.body) return response.body;
    await response.body?.cancel();
    if (![301, 302, 303, 307, 308].includes(response.status)) throw Error('http');
    const location = response.headers.get('location');
    if (!location) throw Error('redirect');
    next = new URL(location, next);
  }
  throw Error('redirect');
}

export async function download(asset, path, request, progress) {
  const file = await open(path, 'wx', 0o600);
  const hash = createHash('sha256');
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 30_000);
  let size = 0;
  try {
    const body = await fetchArchive(asset.url, request, controller.signal);
    for await (const chunk of body) {
      size += chunk.length;
      if (size > asset.size) throw Error('size');
      timer.refresh();
      hash.update(chunk);
      await file.writeFile(chunk);
      progress?.(size, asset.size);
    }
    if (size !== asset.size) throw Error('truncated');
    if (hash.digest('hex') !== asset.digest) throw Error('checksum');
    await file.sync();
  } finally {
    clearTimeout(timer);
    controller.abort();
    await file.close();
  }
}
