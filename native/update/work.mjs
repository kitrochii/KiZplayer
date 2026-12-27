import { lstat, mkdtemp, readdir, realpath, rm, writeFile } from 'node:fs/promises'
import { basename, dirname, join } from 'node:path'

const PREFIX = '.kiz-update-'
const NAME = /^\.kiz-update-[A-Za-z0-9_-]{6,12}$/

export async function inspect(path) {
  try {
    return await lstat(path)
  } catch (error) {
    if (error.code !== 'ENOENT') throw error
  }
}

export async function portable(root) {
  return (await inspect(join(root, 'portable.txt')))?.isFile() === true && !await inspect(join(root, '.git'))
}

export async function validateWork(directory, parent) {
  if (!NAME.test(basename(directory)) || !(await lstat(directory)).isDirectory()) {
    throw new Error('staging')
  }
  const work = await realpath(directory)
  if (dirname(work) !== await realpath(parent) || !(await lstat(join(work, 'staging'))).isFile()
    || await inspect(join(work, 'complete')) || await inspect(join(work, 'previous'))) {
    throw new Error('staging')
  }
  return work
}

export async function createWork(folder) {
  const work = await mkdtemp(join(folder, PREFIX))
  await writeFile(join(work, 'staging'), '', { flag: 'wx', mode: 0o600 })
  return work
}

export async function cleanWork(folder) {
  for (const entry of await readdir(folder, { withFileTypes: true })) {
    if (!entry.isDirectory() || !NAME.test(entry.name)) continue
    const work = join(folder, entry.name)
    try {
      const marker = await inspect(join(work, 'staging'))
      if (!marker?.isFile() || await inspect(join(work, 'previous'))) continue
      const complete = await inspect(join(work, 'complete'))
      if (complete?.isFile() || Date.now() - marker.mtimeMs > 86_400_000) {
        await rm(work, { recursive: true, force: true })
      }
    } catch (error) {
      if (!['ENOENT', 'EBUSY', 'EPERM', 'EACCES', 'ENOTEMPTY'].includes(error.code)) throw error
    }
  }
}
