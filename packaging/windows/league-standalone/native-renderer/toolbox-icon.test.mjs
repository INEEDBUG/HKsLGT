import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { crc32, inflateSync } from 'node:zlib'

const sizes = [16, 24, 32, 48, 64, 256]
const read = path => readFileSync(new URL(path, import.meta.url))

function readPixels(png, size) {
  assert.equal(png.subarray(0, 8).toString('hex'), '89504e470d0a1a0a')
  assert.equal(png.toString('ascii', 12, 16), 'IHDR')
  assert.equal(png.readUInt32BE(16), size)
  assert.equal(png.readUInt32BE(20), size)
  assert.deepEqual([...png.subarray(24, 29)], [8, 6, 0, 0, 0])

  const chunks = []
  let lastChunk
  for (let position = 8; position < png.length;) {
    const length = png.readUInt32BE(position)
    const dataEnd = position + 8 + length
    assert.ok(dataEnd + 4 <= png.length)
    lastChunk = png.toString('ascii', position + 4, position + 8)
    assert.equal(crc32(png.subarray(position + 4, dataEnd)), png.readUInt32BE(dataEnd))
    if (lastChunk === 'IDAT') chunks.push(png.subarray(position + 8, dataEnd))
    position = dataEnd + 4
  }
  assert.equal(lastChunk, 'IEND')

  const stride = 1 + 4 * size
  const byteCount = stride * size
  const rows = inflateSync(Buffer.concat(chunks), { maxOutputLength: byteCount })
  assert.equal(rows.length, byteCount)
  // The generator writes unfiltered RGBA scanlines.
  for (let y = 0; y < size; y++) assert.equal(rows[y * stride], 0)
  return (x, y) => {
    const index = y * stride + 1 + 4 * x
    return rows.subarray(index, index + 4)
  }
}

test('toolbox ICO preserves transparency and a legible paired-sword mark at all six sizes', () => {
  const ico = read('./artwork/toolbox.ico')
  assert.equal(ico.readUInt32LE(0), 0x00010000)
  assert.equal(ico.readUInt16LE(4), sizes.length)

  let offset = 6 + 16 * sizes.length
  for (const [index, size] of sizes.entries()) {
    const entry = 6 + 16 * index
    const last = size - 1
    assert.equal(ico[entry] || 256, size)
    assert.equal(ico[entry + 1] || 256, size)
    assert.equal(ico.readUInt16LE(entry + 4), 1)
    assert.equal(ico.readUInt16LE(entry + 6), 32)
    assert.equal(ico.readUInt32LE(entry + 12), offset)
    const length = ico.readUInt32LE(entry + 8)
    assert.ok(offset + length <= ico.length)
    const pixel = readPixels(ico.subarray(offset, offset + length), size)
    offset += length

    for (const [x, y] of [[0, 0], [last, 0], [0, last], [last, last]]) {
      assert.equal(pixel(x, y)[3], 0, size + 'px icon corner')
    }
    assert.equal(pixel(size / 2, size / 2)[3], 255)

    const goldByQuadrant = [0, 0, 0, 0]
    for (let y = 0; y < size; y++) {
      for (let x = 0; x < size; x++) {
        const [red, green, blue, alpha] = pixel(x, y)
        if (alpha > 240 && red > 165 && green > 115 && red > blue + 25) {
          const quadrant = (y < size / 2 ? 0 : 2) + (x < size / 2 ? 0 : 1)
          goldByQuadrant[quadrant]++
        }
      }
    }
    assert.ok(goldByQuadrant.every(count => count >= size * size * 0.02), size + 'px swords')

    if (size === 256) {
      const at = (x, y) => pixel(Math.round(last * x), Math.round(last * y))
      const cyan = at(0.25, 0.84)
      const deepBlue = at(0.75, 0.63)
      const rim = at(0.36, 0.027)
      assert.ok(cyan[1] > deepBlue[1] + 40 && cyan[2] > deepBlue[2] + 40)
      assert.ok(rim[1] > deepBlue[1] + 100 && rim[2] > deepBlue[2] + 100)
    }
  }
  assert.equal(offset, ico.length)
})

test('the shared toolbox mark keeps the Lucide attribution and feeds the runtime and installer', () => {
  const svg = read('./artwork/toolbox.svg').toString()
  const license = read('./artwork/LUCIDE-LICENSE.txt').toString()
  const renderer = read('./build.mjs').toString()
  const runtime = read('../../stage-league-runtime.ps1').toString()
  const installer = read('../../build-league-installer.ps1').toString()

  assert.match(svg, /Adapted from Lucide 0\.460\.0 swords\.svg; see LUCIDE-LICENSE\.txt/)
  assert.match(license, /Lucide 0\.460\.0 artwork[\s\S]+ISC License[\s\S]+Feather[\s\S]+MIT License/)
  assert.match(renderer, /new URL\('\.\/artwork\/toolbox\.ico', import\.meta\.url\)/)
  assert.match(renderer, /copyFile\(TOOLBOX_ICON, join\(outDir, 'league\.ico'\)\)/)
  assert.match(runtime, /Copy-Item -LiteralPath \(Join-Path \$PSScriptRoot 'league-standalone\/native-renderer\/artwork\/toolbox\.svg'\) -Destination \$logo/)
  assert.match(installer, /Join-Path \$standalone 'native-renderer\/artwork\/toolbox\.ico'/)
  assert.match(installer, /LUCIDE-LICENSE\.txt/)
})
