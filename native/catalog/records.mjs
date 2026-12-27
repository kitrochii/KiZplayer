const versions = /(?<![\p{L}\p{N}_])(?:remix|rework|remake|edit|live|cover|slowed|sped up|nightcore|instrumental|acoustic|karaoke|mashup|bootleg|кавер|ремикс|караоке)(?![\p{L}\p{N}_])/giu;
const aliases = new Map([['плм', 'полматери']]);

export const fold = value => String(value ?? '').toLowerCase().replaceAll('ß', 'ss').replaceAll('ς', 'σ');

export function norm(value) {
  const clean = fold(String(value ?? '').normalize('NFKC')).replaceAll('ё', 'е');
  const tokens = clean.match(/[\p{L}\p{N}_]+/gu) ?? [];
  const feat = tokens.findIndex(token => /^(?:ft|feat|featuring)$/.test(token));
  return (feat < 0 ? tokens : tokens.slice(0, feat)).join(' ');
}

export function artistName(value) {
  const name = norm(value);
  return aliases.get(name) ?? name;
}

export function artistVariants(name) {
  const names = new Set([name, aliases.get(name) ?? name]);
  for (const [alias, artist] of aliases) if (names.has(artist)) names.add(alias);
  return names;
}

export function version(value) {
  return [...new Set(fold(value).match(versions))].sort().join(' ');
}

export function cleanTitle(title) {
  return title.replace(/\s*[-–—(\[]\s*(?:(?:\d{4} )?remaster(?:ed)?(?: \d{4})?|official (?:music )?(?:video|audio)|lyrics?|(?:prod|feat|ft)\.? [^)\]]+)[)\]]?\s*$/i, '').trim();
}

export function song(artist, title, seconds = 0, direct) {
  return { artist: artist.trim(), title: title.trim(), duration: Math.max(0, Math.round(seconds || 0)), direct };
}

export function similarity(left, right) {
  if (left === right) return 1;
  if (!left || !right) return 0;
  const a = Array.from(left).slice(0, 512), b = Array.from(right).slice(0, 512);
  const positions = new Map();
  for (let j = 0; j < b.length; j++) {
    if (!positions.has(b[j])) positions.set(b[j], []);
    positions.get(b[j]).push(j);
  }
  const ranges = [[0, a.length, 0, b.length]];
  let total = 0;
  while (ranges.length) {
    const [start, end, lo, hi] = ranges.pop();
    let x = start, y = lo, size = 0, previous = new Map();
    for (let i = start; i < end; i++) {
      const current = new Map();
      for (const j of positions.get(a[i]) ?? []) {
        if (j < lo) continue;
        if (j >= hi) break;
        const length = (previous.get(j - 1) ?? 0) + 1;
        current.set(j, length);
        if (length > size) {
          size = length;
          x = i - size + 1;
          y = j - size + 1;
        }
      }
      previous = current;
    }
    if (!size) continue;
    total += size;
    if (start < x && lo < y) ranges.push([start, x, lo, y]);
    if (x + size < end && y + size < hi) ranges.push([x + size, end, y + size, hi]);
  }
  return (2 * total) / (a.length + b.length);
}

function delta(row, item) {
  return row.duration && item.duration ? Math.abs(row.duration - item.duration) : 0;
}

export function score(row, item) {
  const a = norm(row.artist.split(',')[0]), b = norm(item.artist);
  const x = norm(row.title), y = norm(item.title);
  if (!a || !b || !x || !y || version(x) !== version(y)) return 0;
  const diff = delta(row, item);
  if (diff > Math.max(15, row.duration * 0.09)) return 0;
  const artist = similarity(a, b), title = similarity(x, y);
  if (artist < 0.76 || title < 0.78) return 0;
  return 0.45 * artist + 0.55 * title - Math.min(diff * 0.004, 0.06);
}

export function closest(row, item) {
  const name = norm(item.title), wanted = norm(row.title);
  if (!name || !wanted) return 0;
  const combined = norm(item.artist + ' ' + item.title);
  const target = norm(row.artist + ' ' + row.title);
  const title = similarity(wanted, name);
  const full = Math.max(similarity(target, combined), similarity(target, name),
    similarity(norm(row.title + ' ' + row.artist), name));
  const match = Math.max(score(row, item), 0.75 * full + 0.25 * title, 0.8 * title);
  return match - Math.min(Math.max(0, delta(row, item) - 3) * 0.005, 0.25);
}

export function bestMatch(row, items, evaluate = score, previous = {}) {
  let { rating = 0, best } = previous;
  for (const item of items) {
    const value = evaluate(row, item);
    if (value > rating) {
      rating = value;
      best = item;
    }
  }
  return { rating, best };
}

export function matchImport(row, item) {
  if (version(row.title) !== version(item.title)) return 0;
  if (item.duration && item.duration <= 31 && (!row.duration || row.duration > 40)) return 0;
  if (delta(row, item) > Math.max(8, row.duration * 0.045)) return 0;
  const name = cleanTitle(item.title);
  const credits = [[item.artist, name]];
  for (const { index } of name.matchAll(/[-–—|]/g)) {
    const left = name.slice(0, index).trim(), right = name.slice(index + 1).trim();
    credits.push([left, right], [right, left]);
  }
  const wanted = artistName(row.artist), target = norm(row.title);
  let best = 0;
  for (const [who, what] of credits) {
    if (norm(cleanTitle(what)) !== target) continue;
    const primary = who.split(/,\s*|\s+&\s+/)[0];
    if (who !== item.artist && artistName(primary) !== wanted) continue;
    for (const credit of [who, primary]) {
      const artist = artistName(credit) === wanted ? row.artist : credit;
      const value = score(row, { ...item, artist, title: row.title });
      if (value >= 0.86) best = Math.max(best, value);
    }
  }
  return best;
}
