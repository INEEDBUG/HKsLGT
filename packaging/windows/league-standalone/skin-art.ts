export type Mode = 'light' | 'dark'
export type BuiltIn = 'kindred' | 'ahri' | 'aurora'
export type Wallpaper = { id: BuiltIn } | { id: 'custom'; name: string; image: Blob }
export type Option = { value: string; label: string }

export function builtInId(mode: Mode, id: unknown): BuiltIn {
  if (id === 'kindred' || id === 'ahri' || id === 'aurora') return id
  return mode === 'dark' ? 'kindred' : 'ahri'
}

const cdn = 'https://game.gtimg.cn/images/lol/act/img/'
const splash = /^https:\/\/game\.gtimg\.cn\/images\/lol\/act\/img\/skin\/big_[a-zA-Z0-9_-]+\.jpg$/
const heroId = /^[1-9]\d{0,5}$/
const validName = (v: unknown): v is string => typeof v === 'string' && v.trim().length > 0 && v.length <= 80

export function heroOptions(data: { hero?: unknown }): Option[] {
  const choices = new Map<string, string>()
  if (Array.isArray(data?.hero)) {
    for (const row of data.hero) {
      if (!heroId.test(String(row?.heroId)) || !validName(row.title)) continue
      choices.set(String(row.heroId), [row.title, row.name, row.alias].filter(validName).join(' · '))
    }
  }
  return Array.from(choices, ([value, label]) => ({ value, label }))
}

export function skinOptions(data: { skins?: unknown }): Option[] {
  const choices = new Map<string, string>()
  if (Array.isArray(data?.skins)) {
    for (const row of data.skins) {
      if (!validName(row?.name) || typeof row.mainImg !== 'string' || !splash.test(row.mainImg)) continue
      if (!choices.has(row.mainImg)) choices.set(row.mainImg, row.name)
    }
  }
  return Array.from(choices, ([value, label]) => ({ value, label }))
}

// The public catalogue contains JSON, despite the .js suffix. Never run it as script.
async function request(url: string, signal: AbortSignal) {
  const response = await fetch(url, {
    signal, credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer'
  })
  if (!response.ok) throw new Error('Artwork request failed')
  return response
}

export async function fetchHeroes(signal: AbortSignal) {
  const response = await request(cdn + 'js/heroList/hero_list.js', signal)
  return heroOptions(await response.json())
}

export async function fetchSkins(id: string, signal: AbortSignal) {
  if (!heroId.test(id)) throw new Error('Invalid champion')
  const response = await request(cdn + 'js/hero/' + id + '.js', signal)
  return skinOptions(await response.json())
}

const limit = 4 * 1024 * 1024
export function checkedImage(value: unknown): value is Blob {
  return value instanceof Blob && value.size > 0 && value.size <= limit &&
    ['image/jpeg', 'image/png', 'image/webp'].includes(value.type)
}

export async function fetchSplash(url: string, signal: AbortSignal) {
  if (!splash.test(url)) throw new Error('Invalid splash URL')
  const response = await request(url, signal)
  if (Number(response.headers.get('content-length')) > limit) throw new Error('Image too large')
  return response.blob()
}

export async function decodeWallpaper(image: Blob) {
  if (!checkedImage(image)) throw new Error('Unsupported image')
  const url = URL.createObjectURL(image)
  try {
    const probe = new Image()
    probe.src = url
    await probe.decode()
    if (!probe.naturalWidth || !probe.naturalHeight || probe.naturalWidth > 4096 || probe.naturalHeight > 4096) {
      throw new Error('Unsupported dimensions')
    }
    return url
  } catch (error) {
    URL.revokeObjectURL(url)
    throw error
  }
}

// One entry per actual colour scheme. A replacement overwrites its predecessor,
// so browsing the catalogue never grows a gallery in the user's profile.
export function wallpaper(mode: Mode, save?: Wallpaper): Promise<Wallpaper | undefined> {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open('hkslgt.overview', 1)
    open.onupgradeneeded = () => open.result.createObjectStore('art')
    open.onerror = () => reject(open.error)
    open.onsuccess = () => {
      const db = open.result
      try {
        const tx = db.transaction('art', save ? 'readwrite' : 'readonly')
        const store = tx.objectStore('art')
        const read = save ? undefined : store.get(mode)
        if (save) store.put(save, mode)
        tx.oncomplete = () => resolve(read?.result)
        tx.onabort = () => reject(tx.error)
      } catch (error) {
        reject(error)
      } finally {
        db.close()
      }
    }
  })
}
