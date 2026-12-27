import { createHash } from 'node:crypto'
import { createReadStream } from 'node:fs'
import { lstat, open } from 'node:fs/promises'

const REPOSITORY = 'kitrochii/KiZplayer'
const API = 'https://api.github.com/repos/' + REPOSITORY + '/releases/latest'
const LIMIT = 400 * 1024 * 1024
const METADATA_LIMIT = 4 * 1024 * 1024

function version(tag) {
  const match = typeof tag === 'string' && /^v?(\d+)\.(\d+)\.(\d+)([a-z]?)$/.exec(tag)
  if (!match) throw new Error('version')
  const parts = match.slice(1, 4).map(Number)
  if (!parts.every(Number.isSafeInteger)) throw new Error('version')
  return [...parts, match[4]]
}

export function newer(tag, current) {
  const a = version(tag)
  const b = version(current)
  const i = a.findIndex((value, i) => value !== b[i])
  return i >= 0 && a[i] > b[i]
}

export function releaseAsset(release, current, windows) {
  const { tag_name: tag, draft, prerelease, assets } = release
  if (draft !== false || prerelease !== false || !newer(tag, current)) return null
  const name = windows
    ? 'KiZplayer-' + tag.replace(/^v/, '') + '-windows-x64.zip'
    : 'KiZplayer-x86_64.AppImage'
  const url = 'https://github.com/' + REPOSITORY + '/releases/download/' + tag + '/' + name
  const asset = assets.find(item => item.name === name)
  if (asset?.browser_download_url !== url || !Number.isSafeInteger(asset.size)
    || asset.size <= 0 || asset.size > LIMIT) throw new Error('asset')
  if (typeof asset.digest !== 'string' || !/^sha256:[0-9a-f]{64}$/.test(asset.digest)) throw new Error('digest')
  return { tag, url, size: asset.size, digest: asset.digest.slice(7) }
}

export async function verify(path, digest) {
  const info = await lstat(path)
  if (!info.isFile() || !info.size || info.size > LIMIT) throw new Error('size')
  const hash = createHash('sha256')
  for await (const chunk of createReadStream(path)) hash.update(chunk)
  if (hash.digest('hex') !== digest) throw new Error('checksum')
}

async function* read(url, limit, headers, request, redirects = 0) {
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), 30_000)
  const { signal } = controller
  try {
    let next = new URL(url)
    for (let i = 0; i <= redirects; i++) {
      if (next.protocol !== 'https:' || next.username || next.password) throw new Error('transport')
      const response = await request(next.href, { headers, signal, redirect: 'manual' })
      if ([301, 302, 303, 307, 308].includes(response.status)) {
        await response.body?.cancel()
        const location = response.headers.get('location')
        if (!location) throw new Error('redirect')
        next = new URL(location, next)
        continue
      }
      if (!response.ok || !response.body) throw new Error('http')
      let size = 0
      for await (const chunk of response.body) {
        size += chunk.length
        if (size > limit) throw new Error('size')
        timer.refresh()
        yield chunk
      }
      return
    }
    throw new Error('redirect')
  } finally {
    clearTimeout(timer)
    controller.abort()
  }
}

export async function latest(current, windows, request = fetch) {
  version(current)
  const headers = { 'User-Agent': 'KiZplayer/' + current, Accept: 'application/vnd.github+json' }
  const chunks = []
  for await (const chunk of read(API, METADATA_LIMIT, headers, request)) chunks.push(chunk)
  return releaseAsset(JSON.parse(Buffer.concat(chunks).toString('utf8')), current, windows)
}

export async function download(asset, path, request = fetch, progress) {
  const file = await open(path, 'wx', 0o600)
  const hash = createHash('sha256')
  let size = 0
  try {
    for await (const chunk of read(asset.url, asset.size, { 'User-Agent': 'KiZplayer' }, request, 6)) {
      size += chunk.length
      hash.update(chunk)
      await file.writeFile(chunk)
      progress?.(size, asset.size)
    }
    if (size !== asset.size) throw new Error('truncated')
    if (hash.digest('hex') !== asset.digest) throw new Error('checksum')
    await file.sync()
  } finally {
    await file.close()
  }
}
