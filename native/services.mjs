import { createInterface } from 'node:readline';
import { pathToFileURL } from 'node:url';

const allowed = new Set([
  'vk', 'client', 'relogin', 'private', 'phone', 'code', 'wait', 'browser', 'launch',
  'adapter', 'engine', 'spotify', 'changed', 'incomplete', 'file', 'empty',
]);

async function service(action, data, callbacks) {
  const { progress, prompt } = callbacks;
  if (action === 'import' || action === 'replace') {
    const { configureNetwork } = await import('./catalog/http.mjs');
    configureNetwork();
    const { replaceMissing, preview } = await import('./import/match.mjs');
    if (action === 'replace') return replaceMissing(data, callbacks);
    const { readPlaylist } = await import('./import/playlists.mjs');
    return preview(await readPlaylist(data, progress), progress);
  }
  const { run } = await import('./cloud/index.mjs');
  return run(action, data, prompt);
}

export async function exchange(action, input, emit, execute = service) {
  const lines = createInterface({ input, crlfDelay: Infinity });
  const reader = lines[Symbol.asyncIterator]();
  async function read() {
    const { done, value } = await reader.next();
    if (done) throw Error('input');
    return JSON.parse(value);
  }
  async function prompt(field) {
    emit({ prompt: field });
    return read();
  }
  const progress = (done, total, phase = 'match') => emit({ progress: [done, total], phase });
  const accept = (position, track) => emit({ position, track });
  try {
    const result = await execute(action, await read(), { prompt, progress, accept });
    emit({ result });
  } catch (error) {
    emit({ error: allowed.has(error.message) ? error.message : action });
  } finally {
    lines.close();
    input.pause();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  await exchange(process.argv[2], process.stdin, event => process.stdout.write(JSON.stringify(event) + '\n'));
}
