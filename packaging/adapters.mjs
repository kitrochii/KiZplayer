import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

const skip = new Set(['node_modules', 'target', 'tests', 'test', '__tests__', '__pycache__']);
const testFile = /(?:^|[._-])(?:test|tests|spec)(?:[._-]|$)/i;

function copyModules(source, destination, top = true) {
  for (const entry of readdirSync(source, { withFileTypes: true })) {
    const name = entry.name;
    if (name.startsWith('.') || skip.has(name)) continue;
    const path = join(source, name);
    if (entry.isDirectory()) {
      copyModules(path, join(destination, name), false);
    } else if (entry.isFile() && (
      (/\.[cm]js$/i.test(name) && !testFile.test(name)) ||
      (top && /^package.*\.json$/.test(name))
    )) {
      mkdirSync(destination, { recursive: true });
      copyFileSync(path, join(destination, name));
    }
  }
}

export function copyAdapters(root, destination) {
  const source = join(root, 'native');
  const target = join(destination, 'native');
  for (const manifest of ['package.json', 'package-lock.json']) {
    if (!existsSync(join(source, manifest))) throw Error('Отсутствует native/' + manifest);
  }
  copyModules(source, target);
  const config = join(source, 'telegram-api.json');
  if (existsSync(config)) copyFileSync(config, join(target, 'telegram-api.json'));
}

export function installDependencies(destination) {
  const args = ['ci', '--omit=dev', '--ignore-scripts', '--no-audit', '--no-fund', '--prefer-offline'];
  const options = { cwd: join(destination, 'native'), stdio: 'inherit', windowsHide: true };
  if (process.platform === 'win32') {
    execFileSync('cmd.exe', ['/d', '/c', 'npm.cmd', ...args], options);
  } else {
    execFileSync('npm', args, options);
  }
}
