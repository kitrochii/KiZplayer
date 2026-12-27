import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { copyAdapters, installDependencies, trimDependencies } from '../adapters.mjs';

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'Тест KiZplayer '));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const app = join(root, 'build');
  const put = (name, data = name) => {
    const path = join(root, 'native', name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, data);
  };
  put('package.json', JSON.stringify({
    name: 'test-adapters', version: '1.0.0', scripts: { postinstall: 'exit 1' },
  }));
  put('package-lock.json', JSON.stringify({
    name: 'test-adapters', version: '1.0.0', lockfileVersion: 3,
    packages: { '': { name: 'test-adapters', version: '1.0.0' } },
  }));
  return { root, app, put };
}

test('в поставку входят вложенные адаптеры и конфигурация без данных аккаунта', t => {
  const { root, app, put } = fixture(t);
  const keep = ['cloud.mjs', 'sources/media/query.mjs', 'spotify.cjs', 'telegram-api.json'];
  const skip = [
    'test_extension.cjs', 'tests/mock.mjs', 'sources/io.test.mjs', 'sources/test-helper.cjs',
    'target/build/lib.mjs', 'node_modules/local/extra.cjs', 'telegram.bin', 'cloud.session',
    'sources/secret.json', 'sources/provider.py', 'src/main.rs',
  ];
  for (const name of [...keep, ...skip]) put(name);
  copyAdapters(root, app);
  for (const name of keep) assert.equal(readFileSync(join(app, 'native', name), 'utf8'), name);
  for (const name of skip) assert.ok(!existsSync(join(app, 'native', name)), name);
  for (const name of ['package.json', 'package-lock.json']) {
    assert.deepEqual(readFileSync(join(app, 'native', name)), readFileSync(join(root, 'native', name)));
  }
});

test('без файла фиксации версий сборка прерывается до установки зависимостей', t => {
  const { root, app } = fixture(t);
  rmSync(join(root, 'native/package-lock.json'));
  assert.throws(() => copyAdapters(root, app), /package-lock\.json/);
  assert.ok(!existsSync(app));
});

test('npm ci пропускает сценарии установки и не требует сети для пустого списка', t => {
  const { root, app } = fixture(t);
  copyAdapters(root, app);
  writeFileSync(join(app, 'native/.npmrc'), 'offline=true\n');
  installDependencies(app);
});

test('в зависимостях остаются рабочие модули и лицензии без установщиков браузера', t => {
  const { root, put } = fixture(t);
  const keep = ['playwright-core/LICENSE', 'playwright-core/lib/api.js', 'lib/native.node'];
  const remove = ['playwright-core/bin/setup.ps1', 'playwright-core/bin/mac.sh', 'lib/a.py', 'lib/a.pyc'];
  for (const name of [...keep, ...remove]) put('node_modules/' + name);
  const modules = join(root, 'native/node_modules');
  trimDependencies(modules);
  for (const name of keep) assert.ok(existsSync(join(modules, name)), name);
  for (const name of remove) assert.ok(!existsSync(join(modules, name)), name);
});
