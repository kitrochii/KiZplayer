import { isDeepStrictEqual as equal } from 'node:util';
import telegram from 'teleproto';
import uploads from 'teleproto/client/uploads';
import { merge, validate } from './merge.mjs';

const { Api, helpers, utils } = telegram;
const TITLE = 'KiZplayer Cloud';
const MARK = 'KiZplayer · playlists v1';
const FILENAME = 'playlists.json';
const LIMIT = 16 * 1024 * 1024;
const empty = { lists: [], liked: [] };

function requirePrivate(group) {
  if (!(group instanceof Api.Channel) || !group.creator || !group.megagroup || group.username ||
      group.usernames?.some(name => name.active)) {
    throw Error('private');
  }
}

async function checkGroup(client, group) {
  requirePrivate(group);
  const channel = utils.getInputChannel(group);
  const { fullChat, chats } = await client.invoke(new Api.channels.GetFullChannel({ channel }));
  const current = chats.find(chat => String(chat.id) === String(group.id));
  requirePrivate(current);
  if (String(fullChat.id) !== String(group.id) || fullChat.about !== MARK ||
      fullChat.participantsCount !== 1 || fullChat.linkedChatId != null) {
    throw Error('private');
  }
}

async function findGroup(client) {
  for await (const { entity } of client.iterDialogs()) {
    if (entity instanceof Api.Channel && entity.creator && entity.megagroup && entity.title === TITLE) {
      return entity;
    }
  }
  const created = await client.invoke(new Api.channels.CreateChannel({
    title: TITLE, about: MARK, megagroup: true,
  }));
  return created.chats[0];
}

async function openGroup(client, state, vault) {
  if (state.group !== undefined) {
    const group = await client.getEntity(new Api.InputPeerChannel({
      channelId: helpers.returnBigInt(state.group),
      accessHash: helpers.returnBigInt(state.access),
    }));
    if (String(group.id) !== state.group) throw Error('private');
    await checkGroup(client, group);
    return group;
  }
  const group = await findGroup(client);
  await checkGroup(client, group);
  await client.editPeerFolders(group, 1);
  vault.store({ session: state.session, group: String(group.id), access: String(group.accessHash) });
  return group;
}

async function latest(client, group) {
  const filter = new Api.InputMessagesFilterDocument();
  for await (const message of client.iterMessages(group, { filter })) {
    if (message.rawText === MARK && message.file?.name === FILENAME) return message;
  }
}

async function readDocument(client, message) {
  const size = Number(message.file.size);
  if (!message.out || !Number.isSafeInteger(size) || size <= 0 || size > LIMIT) throw Error('private');
  const bytes = Buffer.alloc(size);
  let offset = 0;
  for await (const chunk of client.iterDownload(message, { limit: size + 1 })) {
    if (offset + chunk.length > size) throw Error('size');
    bytes.set(chunk, offset);
    offset += chunk.length;
  }
  if (offset !== size) throw Error('size');
  return validate(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)));
}

export async function sync(client, state, local, vault) {
  validate(local);
  const group = await openGroup(client, state, vault);
  const message = await latest(client, group);
  const remote = message ? await readDocument(client, message) : empty;
  const previous = message ? vault.readBase() : undefined;
  const result = merge(previous === undefined ? empty : validate(previous), local, remote);
  if (message && equal(remote, result)) return result;

  const bytes = Buffer.from(JSON.stringify(result));
  if (bytes.length > LIMIT) throw Error('size');
  await checkGroup(client, group);
  if ((await latest(client, group))?.id !== message?.id) throw Error('conflict');
  await client.sendFile(group, {
    file: new uploads.CustomFile(FILENAME, bytes.length, '', bytes),
    caption: MARK,
    silent: true,
    forceDocument: true,
  });
  await client.editPeerFolders(group, 1);
  return result;
}
