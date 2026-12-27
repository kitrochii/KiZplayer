import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdir, mkdtemp, readFile, readdir, rm, stat, utimes, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { applyImage, installImage } from '../update/image.mjs'
import { download, latest, newer, releaseAsset, verify } from '../update/release.mjs'
import { cleanWork, createWork, portable, validateWork } from '../update/work.mjs'

const sha = data => createHash('sha256').update(data).digest('hex')
const image = Buffer.from('7f454c4602010100414902000000000002003e00', 'hex')

async function temporary(t) {
  const dir = await mkdtemp(join(tmpdir(), 'kiz-test-'))
  t.after(() => rm(dir, { recursive: true, force: true, maxRetries: 3 }))
  return dir
}

function fixture(windows = true) {
  const tag = 'v1.5.10'
  const name = windows ? 'KiZplayer-1.5.10-windows-x64.zip' : 'KiZplayer-x86_64.AppImage'
  const asset = {
    name, size: image.length, digest: 'sha256:' + sha(image),
    browser_download_url: 'https://github.com/kitrochii/KiZplayer/releases/download/' + tag + '/' + name,
  }
  return { tag_name: tag, draft: false, prerelease: false, assets: [asset] }
}

test('обновление сравнивает числа версии и буквенный суффикс', () => {
  assert.ok(newer('v1.5.10', '1.5.9a'))
  assert.ok(newer('1.5.10a', '1.5.10'))
  assert.ok(newer('1.5.10b', 'v1.5.10a'))
  assert.equal(newer('1.5.10', '1.5.10a'), false)
  assert.equal(newer('1.5.10', 'v1.5.10'), false)
  for (const tag of ['1.2', '1.2.3-b', '1.2.3A', '1.2.3/', 'v1.2.3' + '\n', '9'.repeat(30) + '.2.3']) {
    assert.throws(() => newer(tag, '1.0.0'), /version/)
  }
})

test('принимается только официальный стабильный релиз для нужной платформы', async () => {
  const release = fixture()
  assert.equal(releaseAsset(release, '1.5.9a', true).tag, 'v1.5.10')
  assert.equal(releaseAsset(release, '1.5.10', true), null)
  for (const key of ['draft', 'prerelease']) {
    assert.equal(releaseAsset({ ...release, [key]: true }, '1.5.9', true), null)
  }
  for (const patch of [
    { browser_download_url: 'https://example.com' }, { digest: null }, { digest: 'sha256:abcd' },
    { size: 0 }, { size: 1.5 }, { size: 401 * 1024 * 1024 },
  ]) {
    const assets = [{ ...release.assets[0], ...patch }]
    assert.throws(() => releaseAsset({ ...release, assets }, '1.0.0', true))
  }
  assert.throws(() => releaseAsset(release, '1.0.0', false))
  const asset = await latest('1.5.9', false, async () => Response.json(fixture(false)))
  assert.ok(asset.url.endsWith('.AppImage'))
  assert.equal(asset.digest, sha(image))
})

test('загрузка ограничивает объём, проверяет SHA-256 и запрещает переход на HTTP', async t => {
  const dir = await temporary(t)
  const asset = releaseAsset(fixture(false), '1.5.9', false)
  const target = join(dir, 'asset')
  const redirected = async url => url === asset.url
    ? Response.redirect('https://cdn.example/release')
    : new Response(image)
  await download(asset, target, redirected)
  assert.deepEqual(await readFile(target), image)
  await verify(target, asset.digest)
  await assert.rejects(verify(target, '0'.repeat(64)), /checksum/)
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

test('очистка затрагивает только завершённые и просроченные рабочие каталоги без резерва', async t => {
  const dir = await temporary(t)
  const complete = await createWork(dir)
  await writeFile(join(complete, 'complete'), '')
  const stale = await createWork(dir)
  await utimes(join(stale, 'staging'), new Date(0), new Date(0))
  const fresh = await createWork(dir)
  const failed = await createWork(dir)
  await mkdir(join(failed, 'previous'))
  await utimes(join(failed, 'staging'), new Date(0), new Date(0))
  const unrelated = join(dir, '.kiz-update-abcdef')
  await mkdir(unrelated)
  await cleanWork(dir)
  assert.equal((await readdir(dir)).length, 3)
  await validateWork(fresh, dir)
  await assert.rejects(validateWork(fresh, unrelated), /staging/)
  await assert.rejects(validateWork(failed, dir), /staging/)
  assert.ok((await stat(unrelated)).isDirectory())
  assert.ok(!await portable(dir))
  await writeFile(join(dir, 'portable.txt'), '1.7.3a')
  assert.ok(await portable(dir))
  await mkdir(join(dir, '.git'))
  assert.ok(!await portable(dir))
})

test('AppImage заменяется только после повторной проверки заголовка, пути и контрольной суммы', async t => {
  const dir = await temporary(t)
  const target = join(dir, 'KiZplayer.AppImage')
  const work = await createWork(dir)
  const staged = join(work, 'release.zip')
  await writeFile(target, 'old')
  await writeFile(staged, 'not an AppImage')
  await assert.rejects(installImage(target, staged), /AppImage/)
  assert.equal(await readFile(target, 'utf8'), 'old')
  await writeFile(target, Buffer.concat([image, Buffer.from('old')]))
  await writeFile(staged, image)
  await assert.rejects(applyImage(target, work, '0'.repeat(64)), /checksum/)
  assert.ok((await stat(target)).size > image.length)
  await applyImage(target, work, sha(image))
  assert.deepEqual(await readFile(target), image)
  assert.ok((await stat(join(work, 'complete'))).isFile())
  if (process.platform !== 'win32') assert.equal((await stat(target)).mode & 0o777, 0o755)
})
