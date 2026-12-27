const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const script = name => new vm.Script(fs.readFileSync(path.join(__dirname, 'extension', name), 'utf8'));
const worker = script('worker.js');
const player = script('player.js');
const youtube = 'https://www.youtube.com/watch?v=abcdefghijk';
const soundcloud = 'https://soundcloud.com/artist/song';

async function playback({target = youtube, current = target, active = true, responses = []} = {}) {
  const saved = active ? {'playback-7': {target, endpoint:'http://127.0.0.1:12345/'}} : {};
  const closed = [];
  const location = new URL(target);
  const sender = {id:'kiz', frameId:0, tab:{id:7}, url:target};
  const media = {readyState:1, paused:false, duration:90, currentTime:10, pause() { this.paused = true; }};
  let listen, requests = 0;
  const chrome = {
    runtime: {
      id:'kiz',
      onMessage:{addListener:fn => { listen = fn; }},
      sendMessage:state => new Promise(resolve => listen(state, sender, resolve))
    },
    storage:{session:{get:async () => saved, remove:async key => { delete saved[key]; }}},
    tabs:{
      get:async () => ({url:current}),
      remove:async id => closed.push(id),
      onRemoved:{addListener() {}}
    }
  };
  worker.runInNewContext({
    URL, chrome, AbortSignal, setTimeout:fn => fn(),
    fetch:async () => {
      const command = responses[requests++];
      if (!command) throw Error('Disconnected');
      return {ok:true, json:async () => command};
    }
  });
  const document = {querySelector:s => s === 'audio' || s.startsWith('video') ? media : null};
  await player.runInNewContext({URL, chrome, location, document, setTimeout:fn => fn()});
  return {requests, closed, paused:media.paused, saved};
}

test('при потере связи закрывается только вкладка воспроизводимого трека', async () => {
  for (const target of [youtube, soundcloud]) {
    assert.deepEqual(await playback({target}), {requests:3, closed:[7], paused:true, saved:{}});
  }
});

test('смена страницы до ответа расширения отменяет закрытие', async () => {
  for (const current of [youtube.replace('abcdefghijk','othertrack1'), soundcloud, 'https://example.org/']) {
    const result = await playback({current});
    assert.deepEqual(result.closed, []);
    assert.deepEqual(result.saved, {});
  }
});

test('обычная вкладка без сеанса остаётся нетронутой', async () => {
  assert.deepEqual(await playback({active:false}), {requests:0, closed:[], paused:false, saved:{}});
});

test('успешный ответ сбрасывает счётчик сбоев до штатной остановки', async () => {
  const responses = [null, null, {}, null, null, {stop:true}];
  assert.deepEqual(await playback({responses}), {requests:6, closed:[7], paused:true, saved:{}});
});
