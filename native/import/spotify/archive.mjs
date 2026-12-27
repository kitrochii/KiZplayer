import { once } from 'node:events'
import { createWriteStream } from 'node:fs'
import { mkdir } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { pipeline } from 'node:stream/promises'
import { crc32 } from 'node:zlib'
import { openPromise } from 'yauzl'

const MAX_BYTES = 1200 * 1024 * 1024
const MAX_ENTRIES = 100_000
const DEVICE = /^(?:con|prn|aux|nul|conin\$|conout\$|(?:com|lpt)[\d¹²³])(?:\.|$)/i

function destination(entry, work, seen, root) {
  const name = entry.fileName
  const directory = name.endsWith('/')
  const parts = (directory ? name.slice(0, -1) : name).split('/')
  const mode = entry.externalFileAttributes >>> 16 & 0xf000
  if ((mode && mode !== (directory ? 0x4000 : 0x8000)) || entry.externalFileAttributes & 0x400) {
    throw Error('archive link')
  }
  if (parts[0] !== root || (parts.length === 1 && !directory)) throw new Error('archive root')
  for (const part of parts) {
    if (!part || /[<>:"\\|?*\x00-\x1f]|[ .]$/.test(part) || DEVICE.test(part)) {
      throw new Error('archive path')
    }
  }
  const key = parts.join('/').normalize('NFC').toLowerCase()
  if (seen.has(key)) throw new Error('archive duplicate')
  seen.add(key)
  return { path: join(work, ...parts), directory }
}

async function unpackFile(archive, entry, path) {
  const input = await archive.openReadStreamPromise(entry)
  let checksum = 0
  await pipeline(input, async function* (chunks) {
    for await (const chunk of chunks) {
      checksum = crc32(chunk, checksum)
      yield chunk
    }
  }, createWriteStream(path, { flags: 'wx' }))
  if (checksum !== entry.crc32) throw new Error('archive checksum')
}

export async function unpack(file, work, root) {
  if (!/^[a-zA-Z0-9_-]+$/.test(root)) throw new Error('archive root')
  const staged = join(work, root)
  await mkdir(staged)
  const archive = await openPromise(file, { strictFileNames: true, autoClose: false })
  let size = 0
  const seen = new Set()
  try {
    if (archive.entryCount > MAX_ENTRIES) throw new Error('archive entries')
    for await (const entry of archive.eachEntry()) {
      size += entry.uncompressedSize
      if (size > MAX_BYTES) throw new Error('archive size')
      const { path, directory } = destination(entry, work, seen, root)
      if (directory) {
        if (entry.uncompressedSize) throw new Error('archive directory')
        await mkdir(path, { recursive: true })
      } else {
        await mkdir(dirname(path), { recursive: true })
        await unpackFile(archive, entry, path)
      }
    }
  } finally {
    const closed = once(archive, 'close')
    archive.close()
    await closed
  }
  return staged
}
