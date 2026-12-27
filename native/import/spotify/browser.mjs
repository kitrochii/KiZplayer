import { fork } from 'node:child_process';
import { portableShell } from './engine.mjs';

const worker = new URL('../../spotify.cjs', import.meta.url);

export function browserPlaylist(id, progress, shell, start = fork) {
  return new Promise((resolve, reject) => {
    const child = start(worker, [id, shell], {
      execArgv: [], windowsHide: true, stdio: ['ignore', 'ignore', 'ignore', 'ipc'],
    });
    let result;
    child.on('message', message => {
      if (message.progress) progress(...message.progress, 'read');
      else result = message;
    });
    child.once('error', () => reject(Error('adapter')));
    child.once('close', () => {
      if (result?.error) reject(Error(result.error));
      else if (Array.isArray(result?.tracks)) resolve(result);
      else reject(Error('launch'));
    });
  });
}

export async function fullPlaylist(id, progress, { engine = portableShell, read = browserPlaylist } = {}) {
  let shell;
  try {
    shell = await engine(progress);
  } catch (cause) {
    throw Error('engine', { cause });
  }
  progress(0, 1, 'read');
  return read(id, progress, shell);
}
