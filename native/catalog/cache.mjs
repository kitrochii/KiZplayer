import { createHash, randomUUID } from 'node:crypto';
import { mkdir, readFile, rename, rm, stat, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

export const data = process.env.KIZ_DATA;
export const music = data && join(data, 'Music');

export function cacheKey(parts) {
  const values = parts.map(value => JSON.stringify(value ?? null).replace(/[^\x00-\x7f]|[\x7f]/g,
    char => '\\u' + char.charCodeAt(0).toString(16).padStart(4, '0')));
  return createHash('sha256').update('[' + values.join(', ') + ']').digest('hex');
}

export async function atomic(path, content) {
  const tmp = path + '.' + randomUUID() + '.part';
  await mkdir(dirname(path), { recursive: true });
  try {
    await writeFile(tmp, content, { flag: 'wx', mode: 0o600 });
    await rename(tmp, path);
  } finally {
    await rm(tmp, { force: true });
  }
}

export async function age(path) {
  const { mtimeMs } = await stat(path);
  return Math.floor((Date.now() - Math.floor(mtimeMs)) / 1000);
}

export function metadataCache(directory, prefix, parts) {
  const key = cacheKey(parts);
  const path = directory && join(directory, prefix + key.slice(0, 2) + '.json');
  return {
    async read(seconds) {
      if (!path) return;
      try {
        const elapsed = await age(path);
        if (elapsed < 0 || elapsed >= seconds) return;
        const entry = JSON.parse(await readFile(path, 'utf8'));
        if (entry.key === key && Array.isArray(entry.rows) && entry.rows.length) {
          return { rows: entry.rows, elapsed };
        }
      } catch {}
    },
    async save(rows) {
      if (path && rows.length) await atomic(path, JSON.stringify({ key, rows })).catch(() => {});
    },
  };
}
