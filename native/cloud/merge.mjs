import { isDeepStrictEqual as equal } from 'node:util';

const sources = new Set(['sc', 'yt', 'bc', 'sp', 'au', 'it', 'dz', 'demo']);
const recordingKey = /^(?:yt|sc|bc|sp):[\w-]{1,100}$/;
const recordingTarget = /^(?:yt|sc|bc|au):[\w-]{1,64}$/;
const replacementKey = /^(?:yt|sc|bc|sp|au|it|dz):[\w-]{1,100}$/;

function object(value) {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function checkTrack(track) {
  if (!object(track) || !sources.has(track.source) ||
      typeof track.id !== 'string' || !/^[\w-]{1,100}$/.test(track.id)) {
    throw Error('track');
  }
  for (const field of ['title', 'artist', 'image', 'url']) {
    if (field in track && typeof track[field] !== 'string') throw Error('track');
  }
  if ('duration' in track && (!Number.isSafeInteger(track.duration) || track.duration < 0)) {
    throw Error('track');
  }
  if (track.image && !track.image.startsWith('https://')) throw Error('image');
  if (track.url && !/^https?:\/\//i.test(track.url)) throw Error('url');
}

export function validate(doc) {
  if (!object(doc) || !Array.isArray(doc.lists) || !Array.isArray(doc.liked)) throw Error('lists');
  const { recordings = {}, replacements = {} } = doc;
  if (!object(recordings)) throw Error('recording');
  for (const [key, target] of Object.entries(recordings)) {
    if (!recordingKey.test(key) || typeof target !== 'string' || !recordingTarget.test(target)) {
      throw Error('recording');
    }
  }
  if (!object(replacements)) throw Error('replacement');
  for (const [key, track] of Object.entries(replacements)) {
    if (!replacementKey.test(key)) throw Error('replacement');
    checkTrack(track);
  }
  doc.liked.forEach(checkTrack);
  for (const list of doc.lists) {
    if (!object(list) || typeof list.name !== 'string' || !Array.isArray(list.tracks)) {
      throw Error('lists');
    }
    list.tracks.forEach(checkTrack);
  }
  return doc;
}

function tracksById(items) {
  const keys = new Map();
  for (const item of items) keys.set(item.source + ':' + item.id, item);
  return keys;
}

function mergeTracks(base, local, remote) {
  if (equal(local, base)) return remote;
  if (equal(remote, base) || equal(local, remote)) return local;
  const old = tracksById(base);
  const left = tracksById(local);
  const right = tracksById(remote);
  const merged = [];
  for (const [key, item] of right) {
    if (!old.has(key) || left.has(key)) merged.push(left.get(key) ?? item);
  }
  for (const [key, item] of left) {
    if (!old.has(key) && !right.has(key)) merged.push(item);
  }
  return merged;
}

function listsByOccurrence(lists) {
  const counts = new Map();
  const index = new Map();
  for (const list of lists) {
    const n = (counts.get(list.name) ?? 0) + 1;
    counts.set(list.name, n);
    index.set(n + ':' + list.name, list);
  }
  return index;
}

function mergeLists(base, local, remote) {
  const old = listsByOccurrence(base);
  const left = listsByOccurrence(local);
  const right = listsByOccurrence(remote);
  const lists = [];
  for (const key of new Set([...right.keys(), ...left.keys()])) {
    const original = old.get(key);
    const a = left.get(key);
    const b = right.get(key);
    const { name, tracks } = a ?? b;
    if (original && (!a || !b)) {
      if (!equal(tracks, original.tracks)) lists.push({ name, tracks });
    } else {
      lists.push({ name, tracks: mergeTracks(original?.tracks ?? [], a?.tracks ?? [], b?.tracks ?? []) });
    }
  }
  return lists;
}

export function merge(base, local, remote) {
  const result = {
    lists: mergeLists(base.lists, local.lists, remote.lists),
    liked: mergeTracks(base.liked, local.liked, remote.liked),
  };
  for (const field of ['replacements', 'recordings']) {
    const old = base[field] ?? {};
    const left = local[field] ?? {};
    const right = remote[field] ?? {};
    const choices = {};
    for (const key of new Set([...Object.keys(left), ...Object.keys(right)])) {
      const value = equal(left[key], old[key]) ? right[key] : left[key];
      if (value !== undefined) choices[key] = value;
    }
    if (Object.keys(choices).length) result[field] = choices;
  }
  return result;
}
