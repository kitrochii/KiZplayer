import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { realpath, rm, writeFile } from 'node:fs/promises'
import { dirname, join, resolve } from 'node:path'
import { applyImage, imagePath } from './update/image.mjs'
import { download, latest } from './update/release.mjs'
import { cleanWork, createWork, portable, validateWork } from './update/work.mjs'

const ROOT = dirname(import.meta.dirname)

export async function check(current, {
  root = ROOT,
  windows = process.platform === 'win32',
  image = process.env.APPIMAGE,
  request = fetch,
} = {}) {
  if (windows ? !await portable(root) : !image) return { status: 'manual' }
  const folder = windows ? await realpath(root) : dirname(await imagePath(image))
  await cleanWork(folder)
  const asset = await latest(current, windows, request)
  if (!asset) return { status: 'current' }
  const work = await createWork(folder)
  try {
    await download(asset, join(work, 'release.zip'), request)
    if (windows) {
      const { prepareWindows } = await import('./update/windows.mjs')
      await prepareWindows(folder, work)
    }
    return { status: 'ready', tag: asset.tag, work, digest: asset.digest }
  } catch (error) {
    await rm(work, { recursive: true, force: true, maxRetries: 3 })
    throw error
  }
}

async function apply(digest, pid, tag) {
  const work = await validateWork(import.meta.dirname, ROOT)
  try {
    const { applyWindows, waitForPlayer } = await import('./update/windows.mjs')
    await waitForPlayer(Number(pid))
    const executable = await applyWindows(work, digest, tag)
    const child = spawn(executable, [], { cwd: ROOT, detached: true, stdio: 'ignore' })
    await once(child, 'spawn')
    child.unref()
  } catch (error) {
    await writeFile(join(work, 'install-error.txt'), error.code || error.name, { flag: 'wx' })
    throw error
  }
}

async function main([action, ...args]) {
  if (action === 'apply' && process.platform === 'win32') {
    await apply(...args)
  } else if (action === 'image' && process.env.APPIMAGE) {
    await applyImage(process.env.APPIMAGE, ...args)
  } else {
    console.log(JSON.stringify(await check(action)))
  }
}

if (process.argv[1] && resolve(process.argv[1]) === import.meta.filename) {
  main(process.argv.slice(2)).catch(error => {
    console.log(JSON.stringify({ status: 'error', reason: error.code || error.name }))
    process.exitCode = 1
  })
}
