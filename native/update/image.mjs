import { chmod, lstat, open, realpath, rename, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { verify } from './release.mjs'
import { validateWork } from './work.mjs'

async function validate(path) {
  if (!(await lstat(path)).isFile()) throw new Error('AppImage')
  const file = await open(path, 'r')
  const header = Buffer.alloc(20)
  try {
    await file.read(header, 0, header.length, 0)
  } finally {
    await file.close()
  }
  if (header.toString('hex', 0, 5) !== '7f454c4602'
    || header.toString('hex', 8, 11) !== '414902'
    || header.readUInt16LE(18) !== 62) throw new Error('AppImage')
}

export async function imagePath(path) {
  const image = await realpath(path)
  await validate(image)
  return image
}

export async function installImage(target, staged) {
  await validate(staged)
  await chmod(staged, 0o755)
  await rename(staged, target)
}

export async function applyImage(path, directory, digest) {
  const image = await imagePath(path)
  const work = await validateWork(directory, dirname(image))
  const staged = join(work, 'release.zip')
  await verify(staged, digest)
  await installImage(image, staged)
  await writeFile(join(work, 'complete'), '', { flag: 'wx' })
}
