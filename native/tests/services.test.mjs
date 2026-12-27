import test from 'node:test';
import assert from 'node:assert/strict';
import { Readable } from 'node:stream';
import { exchange } from '../services.mjs';

async function run(action, values, execute) {
  const out = [];
  const input = Readable.from([values.map(v => JSON.stringify(v) + '\r\n').join('')]);
  await exchange(action, input, event => out.push(event), execute);
  return out;
}

test('обмен с плеером сохраняет ответы в одной порции stdin и не пишет их в stdout', async () => {
  const events = await run('link', ['test', '00000', 'пароль'], async (action, data, { prompt }) => {
    assert.equal(action, 'link');
    assert.equal(data, 'test');
    assert.equal(await prompt('code'), '00000');
    assert.equal(await prompt('password'), 'пароль');
    return true;
  });
  assert.deepEqual(events, [{ prompt: 'code' }, { prompt: 'password' }, { result: true }]);
});

test('прогресс и позиции передаются до итогового ответа', async () => {
  const events = await run('replace', [[]], async (_, data, { accept, progress }) => {
    progress(0, 1, 'read');
    accept(7, { id: 'song' });
    progress(1, 1);
    return true;
  });
  assert.deepEqual(events, [
    { progress: [0, 1], phase: 'read' }, { position: 7, track: { id: 'song' } },
    { progress: [1, 1], phase: 'match' }, { result: true },
  ]);
});

test('подробности исключений и содержимое запроса не попадают в сообщения интерфейса', async () => {
  for (const [message, code] of [['secret data', 'sync'], ['relogin', 'relogin']]) {
    const events = await run('sync', [{}], () => { throw Error(message); });
    assert.deepEqual(events, [{ error: code }]);
  }
  assert.deepEqual(await run('link', [], () => true), [{ error: 'link' }]);
});
