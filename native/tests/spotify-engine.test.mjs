import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { crc32, deflateRawSync } from 'node:zlib'
import { download } from '../update.mjs'
import { unpack } from '../import/spotify/archive.mjs'

async function temporary(t) {
  const dir = await mkdtemp(join(tmpdir(), 'kiz-test-'))
  t.after(() => rm(dir, { recursive: true, force: true, maxRetries: 3 }))
  return dir
}

test('загрузка ограничивает объём, проверяет SHA-256 и запрещает переход на HTTP', async t => {
  const dir = await temporary(t)
  const image = Buffer.from('browser')
  const asset = {
    url: 'https://storage.example/browser.zip',
    size: image.length, digest: createHash('sha256').update(image).digest('hex'),
  }
  const target = join(dir, 'asset')
  const redirected = async url => url === asset.url
    ? Response.redirect('https://cdn.example/release')
    : new Response(image)
  await download(asset, target, redirected)
  assert.deepEqual(await readFile(target), image)
  for (const [name, data] of [
    ['truncated', image.subarray(1)], ['size', Buffer.concat([image, image])], ['checksum', Buffer.alloc(image.length)],
  ]) {
    await assert.rejects(download(asset, join(dir, name), async () => new Response(data)), new RegExp(name))
  }
  let calls = 0
  await assert.rejects(download(asset, join(dir, 'unsafe'), async () => {
    calls++
    return Response.redirect('http://cdn.example/asset')
  }), /transport/)
  assert.equal(calls, 1)
})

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

test('архив браузера проверяет пути, типы, размер, дубликаты и CRC', async t => {
  const cases = [
    ...['../outside', 'shell/../outside', '/shell/file', 'shell/no\\file', 'shell/D:stream',
      'shell/file.', 'shell/CON.txt', 'shell//file', 'other/file'].map(name => [[name]]),
    [['shell/A'], ['shell/a']],
    [['shell/link', 'target', { mode: 0xa1ff }]],
    [['shell/big', 'data', { size: 2 ** 31 }]],
    [['shell/bad', 'data', { checksum: 1 }]],
  ]
  const root = await temporary(t)
  for (const entries of cases) {
    const work = await mkdtemp(join(root, 'test-'))
    const path = join(work, 'shell.zip')
    await writeFile(path, zip(entries))
    await assert.rejects(unpack(path, work, 'shell'))
    await assert.rejects(readFile(join(work, 'outside')), { code: 'ENOENT' })
  }
  await assert.rejects(readFile(join(root, 'outside')), { code: 'ENOENT' })
})
