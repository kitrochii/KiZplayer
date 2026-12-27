const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const test = require('node:test');
const vm = require('node:vm');

const script = name => new vm.Script(fs.readFileSync(path.join(__dirname, 'extension', name), 'utf8'));
const worker = script('worker.js');
const connect = script('connect.js');
const player = script('player.js');
const endpoint = 'http://127.0.0.1:12345/kizplayer/' + 'a'.repeat(48);
const youtube = 'https://www.youtube.com/watch?v=abcdefghijk';
const soundcloud = 'https://soundcloud.com/artist/song';

function browser({url, current = url, pendingUrl, saved = {}, responses = []}) {
  const closed = [];
  const sender = {id:'kiz', frameId:0, tab:{id:7}, url};
  let listen, requests = 0;
  const chrome = {
    runtime: {
      id:'kiz',
      onMessage:{addListener:fn => { listen = fn; }},
      sendMessage:state => new Promise(resolve => listen(state, sender, resolve))
    },
    storage:{session:{
      get:async () => saved,
      set:async values => Object.assign(saved, structuredClone(values)),
      remove:async key => { delete saved[key]; }
    }},
    tabs:{
      get:async () => ({url:current, pendingUrl}),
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
  return {chrome, result:() => ({requests, closed, saved})};
}

async function playback({target = youtube, current, pendingUrl, active = true, responses} = {}) {
  const saved = active ? {'playback-7': {target, endpoint}} : {};
  const {chrome, result} = browser({url:target, current, pendingUrl, saved, responses});
  const location = new URL(target);
  const media = {readyState:1, paused:false, duration:90, currentTime:10, pause() { this.paused = true; }};
  const document = {querySelector:s => s === 'audio' || s.startsWith('video') ? media : null};
  await player.runInNewContext({URL, chrome, location, document, setTimeout:fn => fn()});
  return {...result(), paused:media.paused};
}

async function handshake(response, tab = {}) {
  const {chrome, result} = browser({url:endpoint, responses:[response], ...tab});
  const redirects = [];
  const location = {replace:url => redirects.push(url)};
  await connect.runInNewContext({chrome, location, document:{querySelector:() => true}});
  return {...result(), redirects};
}

test('при отмене до подключения и недоступном мосте закрывается служебная вкладка', async () => {
  for (const response of [{stop:true}, null]) {
    assert.deepEqual(await handshake(response), {requests:1, closed:[7], saved:{}, redirects:[]});
  }
});

test('отмена подключения не закрывает вкладку при смене страницы', async () => {
  assert.deepEqual(await handshake(null, {url:endpoint + '?other'}), {
    requests:0, closed:[], saved:{}, redirects:[]
  });
  for (const tab of [{current:youtube}, {current:endpoint + '?other'}, {pendingUrl:youtube}]) {
    for (const response of [{stop:true}, null]) {
      assert.deepEqual(await handshake(response, tab), {requests:1, closed:[], saved:{}, redirects:[]});
    }
  }
});

test('подключение сохраняет сеанс и открывает трек', async () => {
  const saved = {'playback-7': {target:youtube, endpoint}};
  assert.deepEqual(await handshake({target:youtube}), {requests:1, closed:[], saved, redirects:[youtube]});
});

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

test('не закрывает вкладку, пока загружается новая страница', async () => {
  for (const responses of [[], [{stop:true}]]) {
    const result = await playback({pendingUrl:'https://example.org/', responses});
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
