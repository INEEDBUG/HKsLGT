import assert from 'node:assert/strict'
import { test } from 'node:test'
import { builtInId, heroOptions, skinOptions, checkedImage, fetchSkins } from './skin-art.ts'

test('the legacy wallpaper is the default for each theme until changed', () => {
  for (const mode of ['light', 'dark']) {
    assert.equal(builtInId(mode, 'aurora'), 'aurora')
    assert.equal(builtInId(mode, 'anything'), mode === 'dark' ? 'kindred' : 'ahri')
    assert.equal(builtInId(mode, null), mode === 'dark' ? 'kindred' : 'ahri')
  }
})

test('search includes Chinese name, title and English alias, never an arbitrary path', async () => {
  const hero = { heroId: '103', alias: 'Ahri', name: '九尾妖狐', title: '阿狸' }
  const rows = heroOptions({ hero: [null, hero, { ...hero, heroId: '../1' }, hero] })
  assert.equal(rows.length, 1)
  for (const part of ['九尾妖狐','阿狸','Ahri']) assert.ok(rows[0].label.includes(part))
  await assert.rejects(fetchSkins('../1', new AbortController().signal))
})

test('only unique full-size splash images from the expected origin are offered', () => {
  const mainImg = 'https://game.gtimg.cn/images/lol/act/img/skin/big_80781e0b-153a-4431-ac6e-dd60d89b6368.jpg'
  const base = { name: '高丽风情 阿狸', mainImg }
  const bad = ['data:image/png,abc', mainImg+'?x=1', mainImg.replace('.cn/', '.cn.example.org/'), mainImg.replace('big_', 'small_')]
  const rows = skinOptions({ skins: [base, base, null, ...bad.map(url => ({...base, mainImg:url}))] })
  assert.deepEqual(rows, [{label: base.name, value:mainImg}])
})

test('background limit rejects unexpected or oversized files', () => {
  assert.equal(checkedImage(new Blob(['x'], { type:'image/png' })), true)
  assert.equal(checkedImage(new Blob(['<svg/>'], { type:'image/svg+xml' })), false)
  assert.equal(checkedImage(new Blob([new Uint8Array(4194305)], { type:'image/jpeg' })), false)
  assert.equal(checkedImage(new Blob([], { type:'image/jpeg' })), false)
})
