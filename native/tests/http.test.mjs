import assert from 'node:assert/strict';
import test from 'node:test';
import { bytes, httpsOn, retryNetwork, route } from '../catalog/http.mjs';
import { reason } from '../catalog/errors.mjs';

test('ручной порт и прямое подключение имеют приоритет над системными настройками', () => {
  const env = { HTTPS_PROXY: 'http://localhost:9000' };
  assert.deepEqual(route({ ...env, KIZ_HTTP_PORT: 'direct' }), { mode: 'direct' });
  assert.equal(route({ ...env, KIZ_HTTP_PORT: '3128' }).uri, 'http://127.0.0.1:3128');
  assert.equal(route({ ...env, KIZ_HTTP_PORT: '70000' }).httpsProxy, env.HTTPS_PROXY);
  assert.equal(route({ KIZ_HTTP_PORT: '0' }).mode, 'system');
  assert.equal(route({ KIZ_SYSTEM_PROXY: 'http://localhost:8123' }).mode, 'system-proxy');
});

test('таймауты дают одну повторную попытку, ошибки проверки сертификата сразу возвращаются', async () => {
  const calls = [];
  assert.equal(await retryNetwork(async ipv4 => {
    calls.push(ipv4);
    if (!ipv4) throw Error('timeout');
    return 'ok';
  }), 'ok');
  assert.deepEqual(calls, [false, true]);
  for (const [message, code] of [
    ['ProxyError [SSL: WRONG_VERSION_NUMBER]', 'tls-protocol'],
    ['ERR_TLS_CERT_ALTNAME_INVALID', 'tls-host'], ['CERT_HAS_EXPIRED', 'tls-date'],
    ['certificate is not yet valid', 'tls-date'], ['unable to get local issuer', 'tls-trust'],
    ['Sign in to confirm', 'login'], ['login_required', 'login'], ['HTTP 429', '429'],
    ['HTTP 403', '403'], ['no data', 'unavailable'],
  ]) {
    const error = Error('fetch failed', { cause: Error(message) });
    assert.equal(reason(error), code);
    let count = 0;
    await assert.rejects(retryNetwork(() => { count++; throw error; }), error);
    assert.equal(count, 1);
  }
  assert.equal(reason(Error('ECONNRESET')), 'tls-reset');
});

test('проверяем размер ответа и точные границы разрешённого домена', async () => {
  assert.equal((await bytes(new Response('abcd'), 4)).toString(), 'abcd');
  await assert.rejects(bytes(new Response('abcde'), 4), /size/);
  await assert.rejects(bytes(new Response('a', { headers: { 'content-length': '10' } }), 4), /size/);
  assert.ok(httpsOn('https://i1.sndcdn.com/image', 'sndcdn.com'));
  for (const url of ['http://sndcdn.com', 'https://sndcdn.com.evil', 'https://sndcdn.com@evil', 'https://evilsndcdn.com']) {
    assert.equal(httpsOn(url, 'sndcdn.com'), false);
  }
});
