import { copyFile, cp, mkdir, readFile, readdir, rename, rm, rmdir, unlink, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { setTimeout as delay } from 'node:timers/promises'
import { extract } from './archive.mjs'
import { newer, verify } from './release.mjs'
import { inspect, portable, validateWork } from './work.mjs'

const EXECUTABLE = 'KiZplayer.exe'
const CONFIG = 'native/telegram-api.json'
const LOCK_ERRORS = new Set(['EBUSY', 'EPERM', 'EACCES'])

export async function prepareWindows(root, work) {
  const native = join(root, 'native')
  await copyFile(join(root, 'tools/node.exe'), join(work, 'node.exe'))
  await copyFile(join(native, 'update.mjs'), join(work, 'update.mjs'))
  for (const dir of ['update', 'node_modules/yauzl', 'node_modules/pend']) {
    await cp(join(native, dir), join(work, dir), { recursive: true, force: false, errorOnExist: true })
  }
}

export async function waitForPlayer(pid) {
  if (!Number.isSafeInteger(pid) || pid <= 0 || pid === process.pid) throw new Error('pid')
  const deadline = Date.now() + 30_000
  while (Date.now() < deadline) {
    try {
      process.kill(pid, 0)
    } catch (error) {
      if (error.code === 'ESRCH') return
      throw error
    }
    await delay(100)
  }
  throw new Error('player exit')
}

async function legacyFiles(root) {
  const files = []
  if ((await inspect(join(root, 'native/update.py')))?.isFile()) {
    for (const name of ['live.py', 'music_cache.py']) {
      if ((await inspect(join(root, name)))?.isFile()) files.push(name)
    }
  }
  if ((await inspect(join(root, 'runtime/python.exe')))?.isFile()) files.push('runtime')
  if ((await inspect(join(root, 'media_lib/yt_dlp/__init__.py')))?.isFile()) files.push('media_lib')
  return files
}

export async function swap(root, staged, backup) {
  const names = (await readdir(staged)).filter(name => name !== EXECUTABLE)
  const obsolete = await legacyFiles(root)
  const moves = []
  async function move(from, to) {
    await rename(from, to)
    moves.push([to, from])
  }
  await mkdir(backup)
  try {
    for (const name of [...obsolete, ...names, EXECUTABLE]) {
      const current = join(root, name)
      if (await inspect(current)) await move(current, join(backup, name))
      if (!obsolete.includes(name)) await move(join(staged, name), current)
    }
  } catch (error) {
    const errors = [error]
    for (const [from, to] of moves.reverse()) {
      try {
        await rename(from, to)
      } catch (failure) {
        errors.push(failure)
      }
    }
    if (errors.length > 1) throw new AggregateError(errors, 'rollback')
    await rmdir(backup)
    throw error
  }
}

async function replaceFiles(root, staged, backup) {
  for (let attempt = 1; ; attempt++) {
    try {
      await swap(root, staged, backup)
      return
    } catch (error) {
      if (attempt === 10 || !LOCK_ERRORS.has(error.code) || await inspect(backup)) throw error
      await delay(1_000)
    }
  }
}

async function version(folder) {
  return (await readFile(join(folder, 'portable.txt'), 'utf8')).trim()
}

export async function applyWindows(directory, digest, tag) {
  const work = await validateWork(directory, dirname(directory))
  const root = dirname(work)
  if (!await portable(root) || !(await inspect(join(root, 'native')))?.isDirectory()) {
    throw new Error('not portable')
  }
  const file = join(work, 'release.zip')
  await verify(file, digest)
  const staged = await extract(file, work)
  const incoming = await version(staged)
  if (incoming !== tag.replace(/^v/, '') || !newer(incoming, await version(root))) {
    throw new Error('stale')
  }
  const config = await inspect(join(root, CONFIG))
  if (config) {
    if (!config.isFile()) throw new Error('configuration')
    await copyFile(join(root, CONFIG), join(staged, CONFIG))
  }
  const backup = join(work, 'previous')
  await replaceFiles(root, staged, backup)
  await writeFile(join(work, 'complete'), '', { flag: 'wx' })
  await unlink(file)
  await rm(backup, { recursive: true, force: true, maxRetries: 3 })
  return join(root, EXECUTABLE)
}
