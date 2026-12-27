import assert from 'node:assert/strict';
import test from 'node:test';
import telegram from 'teleproto';
import { createClient, execute } from '../cloud/index.mjs';

const { Api, errors } = telegram;
const api = { apiId: 1, apiHash: 'b'.repeat(32) };
const phone = '+1 (202) 555-0100';

function fixture(overrides = {}) {
  const events = [];
  const saved = [];
  const client = {
    session: { save: () => 'new-session' },
    async connect() { events.push('connect'); },
    async destroy() { events.push('destroy'); },
    async sendCode(config, number) {
      assert.equal(config, api);
      assert.equal(number, '+12025550100');
      return { phoneCodeHash: 'hash' };
    },
    async invoke(request) {
      events.push(request.className);
      if (request instanceof Api.auth.SignIn) return new Api.auth.Authorization({});
      if (request instanceof Api.auth.LogOut) return new Api.auth.LoggedOut({});
      assert.fail(request.className);
    },
    ...overrides,
  };
  const vault = {
    lookup: () => ({ session: 'old-session' }),
    store(value) { saved.push(value); },
    resetBase() { events.push('reset'); },
    clear() { events.push('clear'); },
  };
  function makeClient(session) {
    events.push(session ?? 'empty');
    return client;
  }
  async function prompt(field) {
    events.push(field);
    return field === 'password' ? 'dummy-password' : ' 12345 ';
  }
  return {
    events, saved, vault, client,
    run: (action, data = phone) => execute(action, data, prompt, { api, vault, makeClient }),
  };
}

function legacySession(address) {
  const data = Buffer.concat([Buffer.of(2), Buffer.from(address, 'hex'), Buffer.of(1, 187), Buffer.alloc(256, 0xfb)]);
  return '1' + data.toString('base64').replaceAll('+', '-').replaceAll('/', '_');
}

test('штатный StringSession читает синтетическую строку Telethon без соединения', async () => {
  const old = createClient(legacySession('c0000201'), api);
  try {
    await old.session.load();
    assert.equal(old.session.dcId, 2);
    assert.equal(old.session.serverAddress, '192.0.2.1');
    assert.equal(old.session.port, 443);
    const current = new telegram.sessions.StringSession(old.session.save());
    await current.load();
    assert.equal(current.serverAddress, old.session.serverAddress);
    assert.equal(current.save(), old.session.save());
  } finally {
    await old.destroy();
  }
  assert.throws(() => createClient('unknown-session', api), /relogin/);
});

test('корректный IPv6 читается, ошибочная двойная компрессия ведёт к повторному входу', async () => {
  const current = createClient(legacySession('20010db8000000000000000000000001'), api);
  try {
    assert.equal(current.session.serverAddress, '2001:db8::1');
  } finally {
    await current.destroy();
  }
  const ambiguous = legacySession('20010db8000100000001000000000001');
  assert.throws(() => createClient(ambiguous, api), { message: 'relogin' });
});

test('код и второй фактор читаются через переданный диалог, хранится только сеанс', async () => {
  const f = fixture({
    async invoke(request) {
      assert.ok(request instanceof Api.auth.SignIn);
      assert.equal(request.phoneNumber, '+12025550100');
      assert.equal(request.phoneCode, '12345');
      assert.equal(request.phoneCodeHash, 'hash');
      throw new errors.SessionPasswordNeededError({});
    },
    async signInWithPassword(config, params) {
      assert.equal(config, api);
      assert.equal(await params.password(), 'dummy-password');
    },
  });
  assert.equal(await f.run('link'), true);
  assert.deepEqual(f.events, ['empty', 'connect', 'code', 'password', 'reset', 'destroy']);
  assert.deepEqual(f.saved, [{ session: 'new-session' }]);
});

test('после трёх ошибок вход прерывается, неверный номер отклоняется до соединения', async () => {
  const f = fixture({
    async invoke() { throw new errors.PhoneCodeInvalidError({}); },
  });
  await assert.rejects(f.run('link', '1234567'), /phone/);
  assert.deepEqual(f.events, []);
  await assert.rejects(f.run('link'), /code/);
  assert.deepEqual(f.events, ['empty', 'connect', 'code', 'code', 'code', 'destroy']);
  assert.deepEqual(f.saved, []);
});

test('регистрация не выполняется и состояние не сохраняется при сбое входа', async () => {
  for (const [type, message] of [
    [errors.PhoneNumberInvalidError, /phone/], [errors.PhoneCodeExpiredError, /code/],
    [errors.FloodWaitError, /wait/], [errors.PasswordHashInvalidError, /code/],
    [errors.AuthKeyUnregisteredError, /relogin/], [null, /code/],
  ]) {
    const f = fixture({
      async invoke() {
        if (type) throw new type({ capture: 10 });
        return new Api.auth.AuthorizationSignUpRequired({});
      },
    });
    await assert.rejects(f.run('link'), message);
    assert.deepEqual(f.saved, []);
    assert.equal(f.events.at(-1), 'destroy');
  }
});

test('ошибка хранилища завершает новый сеанс', async () => {
  const f = fixture();
  f.vault.store = () => { throw Error('vault'); };
  await assert.rejects(f.run('link'), /vault/);
  assert.deepEqual(f.events, ['empty', 'connect', 'code', 'auth.SignIn', 'reset', 'auth.LogOut', 'destroy']);
});

test('отключение очищает токен при подтверждении или отозванной сессии, сохраняет при обрыве', async () => {
  const f = fixture();
  assert.equal(await f.run('unlink'), true);
  assert.deepEqual(f.events, ['old-session', 'connect', 'auth.LogOut', 'clear', 'destroy']);
  const revoked = fixture({ async invoke() { throw new errors.AuthKeyUnregisteredError({}); } });
  assert.equal(await revoked.run('unlink'), true);
  assert.ok(revoked.events.includes('clear'));
  const failed = fixture({ async invoke() { throw Error('network'); } });
  await assert.rejects(failed.run('unlink'), /network/);
  assert.deepEqual(failed.events, ['old-session', 'connect', 'destroy']);
});

test('проверка авторизации различает отозванный токен и временную ошибку', async () => {
  for (const [error, message] of [
    [new errors.AuthKeyUnregisteredError({}), /relogin/],
    [new errors.AuthKeyDuplicatedError({}), /relogin/],
    [new errors.FloodWaitError({ capture: 8 }), /wait/],
    [Error('network'), /network/],
  ]) {
    const f = fixture({
      async invoke(request) {
        assert.ok(request instanceof Api.updates.GetState);
        throw error;
      },
    });
    await assert.rejects(f.run('sync', { liked: [], lists: [] }), message);
    assert.deepEqual(f.events, ['old-session', 'connect', 'destroy']);
    assert.deepEqual(f.saved, []);
  }
});
