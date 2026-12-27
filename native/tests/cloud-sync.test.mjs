import assert from 'node:assert/strict';
import test from 'node:test';
import telegram from 'teleproto';
import { sync } from '../cloud/sync.mjs';

const { Api, helpers } = telegram;
const title = 'KiZplayer Cloud';
const mark = 'KiZplayer · playlists v1';
const state = { session: 'fixture', group: '9007199254740993', access: '-9223372036854775807' };
const empty = { liked: [], lists: [] };
const doc = {
  lists: [],
  liked: [{ source: 'yt', id: 'A', title: 'Песня' }],
  replacements: { 'yt:A': { source: 'sc', id: '123', artist: 'Singer', title: 'Song' } },
  recordings: { 'sc:123': 'yt:other' },
};

function channel(extra) {
  return new Api.Channel({
    id: helpers.returnBigInt(state.group),
    accessHash: helpers.returnBigInt(state.access),
    title, creator: true, megagroup: true, ...extra,
  });
}

function document(value) {
  const bytes = Buffer.from(JSON.stringify(value));
  return {
    id: 8, rawText: mark, out: true,
    file: { name: 'playlists.json', size: helpers.returnBigInt(bytes.length) },
    bytes,
  };
}

function fixture(overrides = {}) {
  const group = channel();
  const saved = [];
  const archived = [];
  const uploads = [];
  const calls = [];
  const client = {
    iterDialogs: () => [],
    iterMessages(peer, { filter }) {
      assert.equal(peer, group);
      assert.ok(filter instanceof Api.InputMessagesFilterDocument);
      return [];
    },
    async getEntity(peer) {
      assert.ok(peer instanceof Api.InputPeerChannel);
      assert.equal(String(peer.channelId), state.group);
      assert.equal(String(peer.accessHash), state.access);
      return group;
    },
    async invoke(request) {
      calls.push(request.className);
      if (request instanceof Api.channels.CreateChannel) {
        assert.equal(request.megagroup, true);
        assert.equal(request.about, mark);
        assert.equal(request.title, title);
        return { chats: [group] };
      }
      assert.ok(request instanceof Api.channels.GetFullChannel);
      assert.equal(String(request.channel.channelId), state.group);
      assert.equal(String(request.channel.accessHash), state.access);
      return { chats: [group], fullChat: { id: group.id, about: mark, participantsCount: 1 } };
    },
    async editPeerFolders(peer, id) {
      assert.equal(peer, group);
      archived.push(id);
    },
    async sendFile(peer, params) {
      assert.equal(peer, group);
      uploads.push(params);
    },
    async *iterDownload(message, { limit }) {
      assert.equal(limit, message.bytes.length + 1);
      yield message.bytes.subarray(0, 3);
      yield message.bytes.subarray(3);
    },
    ...overrides,
  };
  const vault = { store: value => saved.push(value), readBase: () => undefined };
  return { client, group, vault, uploads, calls, archived, saved };
}

test('создание, архивирование и повторное чтение группы с полными ID', async () => {
  const f = fixture();
  const result = await sync(f.client, { session: state.session }, doc, f.vault);
  assert.deepEqual(result, doc);
  assert.deepEqual(f.calls, ['channels.CreateChannel', 'channels.GetFullChannel', 'channels.GetFullChannel']);
  assert.deepEqual(f.saved, [state]);
  assert.deepEqual(f.archived, [1, 1]);
  const [{ file, caption, silent, forceDocument }] = f.uploads;
  assert.equal(file.name, 'playlists.json');
  assert.equal(file.size, file.buffer.length);
  assert.deepEqual(JSON.parse(file.buffer), doc);
  assert.equal(caption, mark);
  assert.ok(silent && forceDocument);

  f.client.iterMessages = () => [{ rawText: mark }, { rawText: 'other' }, document(doc)];
  assert.deepEqual(await sync(f.client, state, empty, f.vault), doc);
  assert.equal(f.uploads.length, 1);
  assert.equal(f.saved.length, 1);
});

test('существующая группа находится среди диалогов, база применяется только при наличии версии', async () => {
  const f = fixture();
  f.client.iterDialogs = () => [{ entity: {} }, { entity: f.group }];
  f.client.iterMessages = () => [document(doc)];
  f.vault.readBase = () => doc;
  const result = await sync(f.client, { session: state.session }, empty, f.vault);
  assert.deepEqual(result, empty);
  assert.equal(f.calls[0], 'channels.GetFullChannel');
  assert.deepEqual(f.saved, [state]);
  assert.deepEqual(JSON.parse(f.uploads[0].file.buffer), empty);
  f.client.iterMessages = () => [];
  f.vault.readBase = () => assert.fail('устаревшая база');
  assert.deepEqual(await sync(f.client, state, doc, f.vault), doc);
});

test('смена владельца, публичный адрес, лишние участники и привязка обсуждений останавливают запись', async () => {
  for (const [flags, details] of [
    [{ creator: false }], [{ megagroup: false }], [{ username: 'public' }],
    [{ usernames: [{ active: true }] }], [{}, { linkedChatId: 5 }],
    [{}, { about: 'other' }], [{}, { participantsCount: 2 }],
  ]) {
    const f = fixture();
    const invoke = f.client.invoke;
    f.client.invoke = async request => {
      const result = await invoke(request);
      if (f.calls.length === 2) {
        result.chats = [channel(flags)];
        Object.assign(result.fullChat, details);
      }
      return result;
    };
    await assert.rejects(sync(f.client, state, doc, f.vault), /private/);
    assert.equal(f.uploads.length, 0);
  }
});

test('чужая или чрезмерно большая версия отклоняется до загрузки', async () => {
  for (const msg of [
    { ...document(doc), out: false },
    { ...document(doc), file: { name: 'playlists.json', size: 16777217 } },
  ]) {
    const f = fixture({
      iterMessages: () => [msg],
      iterDownload: () => assert.fail('загрузка запрещена'),
    });
    await assert.rejects(sync(f.client, state, empty, f.vault), /private/);
    assert.equal(f.uploads.length, 0);
  }
});

test('неполный документ, локальные файлы и конфликт версий не перезаписывают историю', async () => {
  const unsafe = { ...empty, liked: [{ source: 'file', id: 'private' }] };
  const f = fixture({ iterMessages: () => [document(unsafe)] });
  await assert.rejects(sync(f.client, state, unsafe, f.vault), /track/);
  assert.equal(f.calls.length, 0);
  await assert.rejects(sync(f.client, state, doc, f.vault), /track/);
  f.client.iterMessages = () => [document(empty)];
  f.client.iterDownload = () => [Buffer.of(1)];
  await assert.rejects(sync(f.client, state, doc, f.vault), /size/);
  f.client.iterDownload = () => [Buffer.alloc(500)];
  await assert.rejects(sync(f.client, state, doc, f.vault), /size/);
  let seen = false;
  f.client.iterMessages = () => {
    if (seen) return [document(doc)];
    seen = true;
    return [];
  };
  await assert.rejects(sync(f.client, state, doc, f.vault), /conflict/);
  assert.equal(f.uploads.length, 0);
});

test('лимит отправки 16 МиБ измеряется в байтах UTF-8', async () => {
  const f = fixture();
  const large = { ...empty, lists: [{ name: 'Ж'.repeat(8388608), tracks: [] }] };
  await assert.rejects(sync(f.client, state, large, f.vault), /size/);
  assert.equal(f.uploads.length, 0);
});
