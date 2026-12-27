import { spawnSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

function optionalJson(path) {
  try {
    return JSON.parse(readFileSync(path, 'utf8').replace(/^\uFEFF/, ''));
  } catch (error) {
    if (error.code !== 'ENOENT') throw error;
  }
}

export function credentials(root, bundled = join(import.meta.dirname, '..')) {
  for (const dir of [root, bundled]) {
    let config;
    try {
      config = optionalJson(join(dir, 'telegram-api.json'));
    } catch {
      throw Error('client');
    }
    if (config === undefined) continue;
    const raw = config?.api_id;
    const apiId = typeof raw === 'string' && /^\d+$/.test(raw) ? Number(raw) : raw;
    const apiHash = config?.api_hash;
    if (Number.isInteger(apiId) && apiId > 0 && apiId <= 0x7fffffff &&
        typeof apiHash === 'string' && /^[a-f0-9]{32}$/i.test(apiHash)) {
      return { apiId, apiHash };
    }
    throw Error('client');
  }
  throw Error('client');
}

function id(value) {
  if (typeof value !== 'string' || !/^-?\d{1,19}$/.test(value)) throw Error('relogin');
  const n = BigInt(value);
  if (BigInt.asIntN(64, n) !== n) throw Error('relogin');
  return n.toString();
}

function sessionState(value) {
  const { session, group, access } = value ?? {};
  if (typeof session !== 'string' || !session.length) throw Error('relogin');
  if (group === undefined && access === undefined) return { session };
  const channel = id(group);
  if (BigInt(channel) <= 0n) throw Error('relogin');
  return { session, group: channel, access: id(access) };
}

export function decodeState(bytes) {
  try {
    const state = JSON.parse(bytes.toString('utf8'), (key, value, context) => {
      if ((key === 'group' || key === 'access') && typeof value === 'number') {
        return context.source;
      }
      return value;
    });
    return sessionState(state);
  } catch {
    throw Error('relogin');
  }
}

function windowsCommand(action) {
  const method = action === 'store' ? 'Protect' : 'Unprotect';
  const script = [
    "$ErrorActionPreference = 'Stop'",
    'Add-Type -AssemblyName System.Security',
    '$inputData = [IO.MemoryStream]::new()',
    '[Console]::OpenStandardInput().CopyTo($inputData)',
    '$scope = [Security.Cryptography.DataProtectionScope]::CurrentUser',
    '$bytes = [Security.Cryptography.ProtectedData]::' + method + '($inputData.ToArray(), $null, $scope)',
    '[Console]::OpenStandardOutput().Write($bytes, 0, $bytes.Length)',
  ].join('; ');
  return ['-NoLogo', '-NonInteractive', '-NoProfile', '-Command', script];
}

function secretCommand(action) {
  const args = [action];
  if (action === 'store') args.push('--label=KiZplayer Telegram');
  return [...args, 'application', 'KiZplayer', 'service', 'telegram'];
}

function writeToken(path, bytes) {
  const temp = path + '.' + randomUUID();
  try {
    writeFileSync(temp, bytes, { flag: 'wx', mode: 0o600 });
    renameSync(temp, path);
  } finally {
    rmSync(temp, { force: true });
  }
}

export function createVault(root, platform = process.platform, execute = spawnSync) {
  const token = join(root, 'telegram.bin');
  const base = join(root, 'telegram-base.json');
  const windows = platform === 'win32';
  const command = windows
    ? join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe')
    : 'secret-tool';

  function secret(action, input) {
    const args = windows ? windowsCommand(action) : secretCommand(action);
    const response = execute(command, args, { input, timeout: 60000, windowsHide: true });
    if (response.status !== 0 || (windows && !response.stdout?.length)) throw Error('vault');
    return response.stdout;
  }

  return {
    lookup() {
      const raw = secret('lookup', windows ? readFileSync(token) : undefined);
      return decodeState(raw);
    },
    store(state) {
      const input = Buffer.from(JSON.stringify(sessionState(state)));
      const output = secret('store', input);
      writeToken(token, windows ? output : Buffer.alloc(0));
    },
    readBase() {
      return optionalJson(base);
    },
    resetBase() {
      rmSync(base, { force: true });
    },
    clear() {
      if (!windows) secret('clear');
      rmSync(token, { force: true });
      rmSync(base, { force: true });
    },
  };
}
