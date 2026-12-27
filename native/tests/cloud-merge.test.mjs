import assert from 'node:assert/strict';
import test from 'node:test';
import { merge, validate } from '../cloud/merge.mjs';

const empty = { lists: [], liked: [] };
const [a, b, c, d] = [...'abcd'].map(id => ({ source: 'yt', id }));
const mix = (...tracks) => ({ name: 'Mix', tracks });
const doc = (...liked) => ({ liked, lists: [mix(...liked)] });

test('удаление побеждает неизменённый трек, новые треки обеих сторон остаются', () => {
  assert.deepEqual(merge(doc(a, b), doc(a, c), doc(b, d)), doc(d, c));
  assert.deepEqual(merge(doc(a), doc(a), doc(a, b, a)), doc(a, b, a));
  assert.deepEqual(merge(doc(a), doc(b, a, a), doc(a)), doc(b, a, a));
  const edited = { ...a, title: 'Новый заголовок' };
  assert.deepEqual(merge(doc(a), doc(edited, c), doc(a, b)), doc(edited, b, c));
});

test('одноимённые списки объединяются по порядковому номеру', () => {
  const base = { ...empty, lists: [mix(a), mix(b), mix(c)] };
  const local = { ...empty, lists: [mix(a, d), mix(b)] };
  const remote = { ...empty, lists: [mix(a), mix(d), mix(c)] };
  assert.deepEqual(merge(base, local, remote).lists, [mix(a, d), mix(d)]);
  remote.lists[2] = mix(c, d);
  assert.deepEqual(merge(base, local, remote).lists, [mix(a, d), mix(d), mix(c, d)]);
  assert.deepEqual(merge(base, remote, local).lists, [mix(a, d), mix(d), mix(c, d)]);
});

test('сброс замены и запись нового источника независимы для каждого ID', () => {
  const base = { ...empty, replacements: { 'yt:first': a, 'yt:second': b }, recordings: { 'yt:b': 'sc:2' } };
  const local = { ...empty, replacements: { 'yt:second': b, 'sp:third': a } };
  const remote = { ...empty, replacements: { 'yt:first': a, 'yt:second': c }, recordings: { 'yt:b': 'yt:2', 'sp:c': 'au:1' } };
  assert.deepEqual(merge(base, local, remote), {
    ...empty,
    replacements: { 'yt:second': c, 'sp:third': a },
    recordings: { 'sp:c': 'au:1' },
  });
});

test('синхронизация отклоняет локальные пути, посторонние источники и ошибочные поля', () => {
  const file = { source: 'file', id: 'private' };
  for (const invalid of [
    null, {}, { lists: {}, liked: [] }, doc(file), doc({ ...a, id: '/private/song' }),
    doc({ ...a, id: [] }), doc({ ...a, id: 'я' }), doc({ ...a, source: 'win' }),
    doc({ ...a, image: 'file:///private/cover.jpg' }), doc({ ...a, url: 'C:/Music/song' }),
    doc({ ...a, duration: -1 }), doc({ ...a, title: {} }),
    { ...empty, lists: [mix(file)] }, { ...empty, replacements: { 'file:private': a } },
    { ...empty, replacements: { 'yt:first': file } }, { ...empty, recordings: { 'sp:x': 'sc:../private' } },
    { ...empty, recordings: { 'sp:x': ['sc:1'] } }, { ...empty, replacements: [] },
  ]) assert.throws(() => validate(invalid));
  const valid = { ...doc(a, b), replacements: { 'sp:first': c }, recordings: { 'sc:a': 'yt:b' } };
  assert.equal(validate(valid), valid);
});
