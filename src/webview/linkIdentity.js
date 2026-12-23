// What this browser keeps for one link, and nothing else (docs/06 §10, Display Name and
// Author Key): the optional display name and the 128-bit author key its comments carry.
// Kept under the link, so nothing kept for one link works against another.

const keyFor = (link) => `cortexmd-link:${link}`

export class LinkIdentity {
  #storage
  #key
  // What was last written, for what storage refused or lost since.
  #memory = null

  constructor(link, storage = globalThis.localStorage) {
    this.#storage = storage
    this.#key = keyFor(link)
  }

  #read() {
    try {
      const saved = JSON.parse(this.#storage?.getItem(this.#key) ?? 'null')
      return saved && typeof saved === 'object' ? saved : {}
    } catch {
      return {}
    }
  }

  #write(next) {
    try {
      this.#storage?.setItem(this.#key, JSON.stringify(next))
    } catch {
      // Storage off or full: the name and key last for this visit only.
    }
    this.#memory = next
  }

  #current() {
    // Storage first: another tab may have made the key since.
    return { ...this.#memory, ...this.#read() }
  }

  // The display name, or null before one was asked for; '' when left empty.
  get displayName() {
    const name = this.#current().displayName
    return typeof name === 'string' ? name : null
  }

  // Keeps `name`; '' records that the reader chose none, so it isn't asked again.
  rememberName(name) {
    this.#write({ ...this.#current(), displayName: name.trim() })
  }

  // The author key, or null while this browser has none and so owns no comment.
  get savedAuthorKey() {
    const saved = this.#current().authorKey
    return typeof saved === 'string' && /^[0-9a-f]{32}$/.test(saved) ? saved : null
  }

  // The author key, made on first use.
  authorKey() {
    const saved = this.savedAuthorKey
    if (saved) return saved
    const bytes = crypto.getRandomValues(new Uint8Array(16))
    const key = [...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('')
    this.#write({ ...this.#current(), authorKey: key })
    return key
  }
}
