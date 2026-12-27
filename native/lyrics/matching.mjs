import { fold, version } from '../catalog/records.mjs';

const tag = [
  /(?:feat(?:uring)?\.?|ft\.?|prod\.?|при уч\.?)\s+[^()[\]]+/,
  /(?:\d{4} )?remaster(?:ed)?(?: \d{4})?/,
  /official (?:music )?(?:video|audio|visualizer)/,
  /lyrics?(?: video)?|текст(?: песни)?|официальный клип|(?:full )?hd|4k/,
].map(pattern => pattern.source).join('|');

const wrapped = new RegExp('[\\[(]\\s*(?:' + tag + ')\\s*[\\])]', 'giu');
const suffix = new RegExp('(?:\\s+[-–—|]\\s+|\\s+(?=feat|ft|prod))(?:' + tag + ')$', 'iu');
const extraVersion = /(?<![\p{L}\p{N}_])инструментал(?![\p{L}\p{N}_])/iu;

export function compact(text) {
  return fold(text.normalize('NFKC')).replaceAll('ё', 'е').replace(/[^\p{L}\p{N}]/gu, '');
}

function key(text) {
  const latin = text.normalize('NFC').replace(/\p{Script=Latin}/gu, ch => ch.normalize('NFD')[0]);
  return compact(latin);
}

export function cleanTitle(text) {
  return text.trim().replace(/\.(?:mp3|wav|flac|m4a|ogg|aac)$/i, '')
    .replace(wrapped, ' ').trim().replace(suffix, '')
    .replace(/\s+/gu, ' ').replace(/^[ «»"“”]+|[ «»"“”]+$/g, '');
}

function credits(text) {
  return text.split(/[,;]|\s+(?:&|x|×|feat(?:uring)?\.?|ft\.?|и|with)\s+/iu)
    .map(value => value.trim()).filter(compact);
}

function splitCredit(text) {
  const delimiter = /\s+[-–—|:]\s*|[-–—|]\s+|[–—|]/u.exec(text);
  if (!delimiter) return;
  const left = text.slice(0, delimiter.index).trim();
  const right = text.slice(delimiter.index + delimiter[0].length).trim();
  if (compact(left) && compact(right)) return [left, right];
}

export function queriesFor(title, artist) {
  const name = cleanTitle(title) || title.trim();
  if (!compact(name)) return [];
  const author = artist.trim().replace(/(?:\s*-\s*Topic|VEVO)$/i, '').trim();
  const artists = credits(author);
  const pair = splitCredit(name);
  const result = [];
  function add(track, credit) {
    if (!result.some(([t, a]) => t === track && a === credit)) result.push([track, credit]);
  }
  if (pair && !version(name) && !extraVersion.test(name)) {
    add(pair[1], pair[0]);
    add(pair[0], pair[1]);
  }
  if (artists.length) {
    add(name, author);
    for (const credit of artists.slice(0, 2)) add(name, credit);
    if (!pair && Array.from(compact(author)).length >= 3) add(author, name);
  }
  if (Array.from(compact(name)).length >= 4) add(name, '');
  return result;
}

export function matcher(title, artist, duration) {
  const wanted = key(cleanTitle(title));
  const owner = key(artist || '');
  const artists = new Set(credits(artist || '').map(key));
  return row => {
    const name = cleanTitle(row.trackName || '');
    const aligned = duration > 0 && Math.abs((row.duration || 0) - duration) <= 3;
    if (!wanted || key(name) !== wanted) {
      if (!artist || !aligned) return 0;
      const pair = splitCredit(name);
      if (!pair) return 0;
      const [left, right] = pair.map(key);
      return (left === wanted && artists.has(right)) || (right === wanted && artists.has(left)) ? 2 : 0;
    }
    if (!artist) return 1;
    const who = row.artistName || '';
    if (key(who) === owner) return 5;
    const found = new Set(credits(who).map(key));
    if (!artists.size || !found.size) return 0;
    if (artists.size === found.size && artists.isSubsetOf(found)) return 4;
    if (aligned && (artists.isSubsetOf(found) || found.isSubsetOf(artists))) return 3;
    return 0;
  };
}
