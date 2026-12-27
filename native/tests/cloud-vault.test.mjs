import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { createVault, credentials, decodeState } from '../cloud/vault.mjs';

function temporary(t) {
  const dir = mkdtempSync(join(tmpdir(), 'kiz-vault-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

const state = { session: 'fake-session', group: '9007199254740993', access: '-9223372036854775807' };

test('старое состояние с числовыми идентификаторами Telegram сохраняет все биты', () => {
  const legacy = '{"session":"fake-session","group":9007199254740993,"access":-9223372036854775807}';
  assert.deepEqual(decodeState(Buffer.from(legacy)), state);
  assert.deepEqual(decodeState(Buffer.from(JSON.stringify(state))), state);
  for (const faulty of [
    {}, { session: '' }, { ...state, group: 0 }, { ...state, access: undefined },
    { ...state, access: '9223372036854775808' }, { ...state, access: 1.5 },
  ]) assert.throws(() => decodeState(Buffer.from(JSON.stringify(faulty))), /relogin/);
});

test('API приложения читается из каталога данных с приоритетом над поставкой', t => {
  const data = temporary(t);
  const bundled = temporary(t);
  assert.throws(() => credentials(data, bundled), /client/);
  const api_hash = 'b'.repeat(32);
  writeFileSync(join(bundled, 'telegram-api.json'), JSON.stringify({ api_id: 1, api_hash }));
  assert.deepEqual(credentials(data, bundled), { apiId: 1, apiHash: api_hash });
  writeFileSync(join(data, 'telegram-api.json'), '\uFEFF' + JSON.stringify({ api_id: '2', api_hash }));
  assert.deepEqual(credentials(data, bundled), { apiId: 2, apiHash: api_hash });
});

test('DPAPI видит данные только через каналы процесса и не портит старый токен при ошибке', t => {
  const root = temporary(t);
  const path = join(root, 'telegram.bin');
  const sealed = Buffer.from([2, 0, 0, 255, 13, 10]);
  let input;
  let fail = false;
  const vault = createVault(root, 'win32', (exe, args, options) => {
    assert.match(exe, /powershell.exe$/i);
    assert.ok(!args.join(' ').includes(state.session));
    assert.equal(options.windowsHide, true);
    assert.match(args.at(-1), /CurrentUser/);
    if (fail) return { status: 1 };
    if (args.at(-1).includes('::Protect(')) {
      input = options.input;
      return { status: 0, stdout: sealed };
    }
    assert.deepEqual(options.input, sealed);
    return { status: 0, stdout: input };
  });
  vault.store({ ...state, phone: 'secret' });
  assert.deepEqual(readFileSync(path), sealed);
  assert.deepEqual(JSON.parse(input), state);
  assert.deepEqual(vault.lookup(), state);
  fail = true;
  assert.throws(() => vault.store({ session: 'new' }), /vault/);
  assert.deepEqual(readFileSync(path), sealed);
  assert.deepEqual(readdirSync(root), ['telegram.bin']);
  vault.clear();
  assert.deepEqual(readdirSync(root), []);
});

test('Linux сохраняет пустую метку и обращается к прежней записи secret-tool', t => {
  const root = temporary(t);
  const base = join(root, 'telegram-base.json');
  let saved;
  const actions = [];
  const vault = createVault(root, 'linux', (exe, args, { input }) => {
    assert.equal(exe, 'secret-tool');
    assert.deepEqual(args.slice(-4), ['application', 'KiZplayer', 'service', 'telegram']);
    assert.ok(!args.join(' ').includes(state.session));
    actions.push(args[0]);
    if (args[0] === 'store') saved = input;
    return { status: 0, stdout: saved };
  });
  writeFileSync(base, '{"lists":[],"liked":[]}');
  assert.deepEqual(vault.readBase(), { lists: [], liked: [] });
  vault.resetBase();
  assert.equal(vault.readBase(), undefined);
  vault.store(state);
  assert.equal(readFileSync(join(root, 'telegram.bin')).length, 0);
  assert.deepEqual(vault.lookup(), state);
  writeFileSync(base, '{}');
  vault.clear();
  assert.deepEqual(actions, ['store', 'lookup', 'clear']);
  assert.deepEqual(readdirSync(root), []);
});
