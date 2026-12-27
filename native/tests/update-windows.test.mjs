import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { cp, mkdir, mkdtemp, readFile, readdir, rename, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import test from 'node:test'
import { pathToFileURL } from 'node:url'
import { crc32, deflateRawSync } from 'node:zlib'
import { check } from '../update.mjs'
import { extract } from '../update/archive.mjs'
import { applyWindows, swap, waitForPlayer } from '../update/windows.mjs'
import { createWork, inspect } from '../update/work.mjs'

const sha = data => createHash('sha256').update(data).digest('hex')
const native = resolve(import.meta.dirname, '..')

async function temporary(t) {
  const dir = await mkdtemp(join(tmpdir(), 'kiz-test-win-'))
  t.after(() => rm(dir, { recursive: true, force: true, maxRetries: 3 }))
  return dir
}

async function file(dir, name, data = 'old') {
  const path = join(dir, name)
  await mkdir(dirname(path), { recursive: true })
  await writeFile(path, data)
  return path
}

function zip(entries) {
  const local = []
  const central = []
  let offset = 0
  for (const [path, content = 'new', overrides = {}] of entries) {
    const name = Buffer.from(path)
    const data = Buffer.from(content)
    const compressed = deflateRawSync(data)
    const header = Buffer.alloc(30)
    header.writeUInt32LE(0x04034b50)
    header.writeUInt16LE(20, 4)
    header.writeUInt16LE(0x800, 6)
    header.writeUInt16LE(8, 8)
    header.writeUInt32LE(overrides.checksum ?? crc32(data), 14)
    header.writeUInt32LE(compressed.length, 18)
    header.writeUInt32LE(overrides.size ?? data.length, 22)
    header.writeUInt16LE(name.length, 26)
    local.push(header, name, compressed)
    const record = Buffer.alloc(46)
    record.writeUInt32LE(0x02014b50)
    record.writeUInt16LE(0x0314, 4)
    header.copy(record, 6, 4, 30)
    record.writeUInt32LE((overrides.mode ?? 0x81a4) * 65536, 38)
    record.writeUInt32LE(offset, 42)
    central.push(record, name)
    offset += header.length + name.length + compressed.length
  }
  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50)
  end.writeUInt16LE(entries.length, 8)
  end.writeUInt16LE(entries.length, 10)
  end.writeUInt32LE(Buffer.concat(central).length, 12)
  end.writeUInt32LE(offset, 16)
  return Buffer.concat([...local, ...central, end])
}

function windowsArchive(version = '1.7.4') {
  return zip([
    ['KiZplayer/', '', { mode: 0x41ed }],
    ['KiZplayer/KiZplayer.exe'], ['KiZplayer/portable.txt', version],
    ['KiZplayer/native/update.mjs'], ['KiZplayer/native/package.json', '{}'],
    ['KiZplayer/native/node_modules/yauzl/index.js'], ['KiZplayer/native/node_modules/pend/index.js'],
    ['KiZplayer/native/telegram-api.json', 'default'],
    ['KiZplayer/tools/node.exe'], ['KiZplayer/tools/ffmpeg.exe'],
  ])
}

test('ZIP проверяет пути, типы, размер, дубликаты и CRC до замены файлов', async t => {
  const root = await temporary(t)
  const unsafe = [
    '../outside', 'KiZplayer/../outside', '/KiZplayer/native/file', 'KiZplayer/native/no\\file',
    'KiZplayer/native/D:stream', 'KiZplayer/native/file.', 'KiZplayer/tools/CON.txt',
    'KiZplayer/native/NUL', 'KiZplayer/native//file', 'KiZplayer/my-music',
  ]
  const cases = [
    ...unsafe.map(name => [[name]]),
    [['KiZplayer/tools/a'], ['KiZplayer/tools/A']],
    [['KiZplayer/native/link', 'target', { mode: 0xa1ff }]],
    [['KiZplayer/native/big', 'data', { size: 2 ** 31 }]],
    [['KiZplayer/native/bad', 'data', { checksum: 1 }]],
    [['KiZplayer/tools/node.exe']],
  ]
  for (const entries of cases) {
    const work = await createWork(root)
    const path = await file(work, 'release.zip', zip(entries))
    await assert.rejects(extract(path, work), error => !/incomplete/.test(error.message) || entries === cases.at(-1))
    assert.equal(await inspect(join(work, 'outside')), undefined)
  }
  assert.equal(await inspect(join(root, 'outside')), undefined)
})

test('сбой при последней замене возвращает исполняемый файл и предыдущие модули', async t => {
  const root = await temporary(t)
  const work = await createWork(root)
  const staged = join(work, 'KiZplayer')
  await file(root, 'native/update.py')
  await file(root, 'runtime/python.exe')
  await file(root, 'KiZplayer.exe')
  await file(staged, 'native/update.mjs', 'new')
  await file(staged, 'tools/node.exe', 'new')
  await assert.rejects(swap(root, staged, join(work, 'previous')), { code: 'ENOENT' })
  for (const path of ['KiZplayer.exe', 'native/update.py', 'runtime/python.exe']) {
    assert.equal(await readFile(join(root, path), 'utf8'), 'old')
  }
  assert.equal(await inspect(join(root, 'tools')), undefined)
  assert.equal(await readFile(join(staged, 'native/update.mjs'), 'utf8'), 'new')
})

test('новая поставка заменяет старые адаптеры и сохраняет Telegram и пользовательские данные', async t => {
  const root = await temporary(t)
  const work = await createWork(root)
  const legacy = ['live.py', 'music_cache.py', 'runtime/python.exe', 'media_lib/yt_dlp/__init__.py', 'native/update.py', 'native/sources.py']
  for (const name of [...legacy, 'KiZplayer.exe', 'native/telegram-api.json', 'музыка/song.wav']) {
    await file(root, name)
  }
  await file(root, 'portable.txt', '1.7.3a')
  const archive = windowsArchive()
  await file(work, 'release.zip', archive)
  const exe = await applyWindows(work, sha(archive), 'v1.7.4')
  assert.equal(await readFile(exe, 'utf8'), 'new')
  assert.equal(await readFile(join(root, 'portable.txt'), 'utf8'), '1.7.4')
  assert.equal(await readFile(join(root, 'native/telegram-api.json'), 'utf8'), 'old')
  assert.equal(await readFile(join(root, 'музыка/song.wav'), 'utf8'), 'old')
  for (const name of legacy) assert.equal(await inspect(join(root, name)), undefined)
  assert.deepEqual((await readdir(work)).sort(), ['KiZplayer', 'complete', 'staging'])
})

test('контрольная сумма, тип установки и версия проверяются заново при установке', async t => {
  const root = await temporary(t)
  await file(root, 'native/update.mjs')
  await file(root, 'KiZplayer.exe')
  await file(root, 'portable.txt', '1.7.3a')
  for (const version of ['1.7.3a', '1.7.2', '1.8.0']) {
    const work = await createWork(root)
    const archive = windowsArchive(version)
    await file(work, 'release.zip', archive)
    await assert.rejects(applyWindows(work, '0'.repeat(64), 'v1.7.4'), /checksum/)
    await assert.rejects(applyWindows(work, sha(archive), 'v1.7.4'), /stale/)
    assert.equal(await readFile(join(root, 'KiZplayer.exe'), 'utf8'), 'old')
  }
  await mkdir(join(root, '.git'))
  await assert.rejects(applyWindows(await createWork(root), 'x', 'v1.7.4'), /not portable/)
  await assert.rejects(waitForPlayer(0), /pid/)
  await assert.rejects(waitForPlayer(process.pid), /pid/)
})

test('обновлятор загружается из отдельной папки даже после перемещения native и tools', async t => {
  const root = await temporary(t)
  const archive = windowsArchive()
  const name = 'KiZplayer-1.7.4-windows-x64.zip'
  const asset = {
    name, size: archive.length, digest: 'sha256:' + sha(archive),
    browser_download_url: 'https://github.com/kitrochii/KiZplayer/releases/download/v1.7.4/' + name,
  }
  const release = { tag_name: 'v1.7.4', draft: false, prerelease: false, assets: [asset] }
  const request = async url => url === asset.browser_download_url ? new Response(archive) : Response.json(release)
  const options = { root, windows: true, request }
  assert.deepEqual(await check('1.7.3a', options), { status: 'manual' })
  await file(root, 'portable.txt', '1.7.3a')
  assert.deepEqual(await check('1.7.4', options), { status: 'current' })
  await file(root, 'tools/node.exe', 'fake-node')
  for (const name of ['update.mjs', 'update', 'node_modules/yauzl', 'node_modules/pend']) {
    await cp(join(native, name), join(root, 'native', name), { recursive: true })
  }
  const result = await check('1.7.3a', options)
  assert.equal(result.status, 'ready')
  assert.equal(result.digest, sha(archive))
  await rename(join(root, 'native'), join(root, 'old-native'))
  await rename(join(root, 'tools'), join(root, 'old-tools'))
  assert.equal(await readFile(join(result.work, 'node.exe'), 'utf8'), 'fake-node')
  const staged = await import(pathToFileURL(join(result.work, 'update/archive.mjs')))
  const directory = await staged.extract(join(result.work, 'release.zip'), result.work)
  assert.equal(await readFile(join(directory, 'portable.txt'), 'utf8'), '1.7.4')
})
