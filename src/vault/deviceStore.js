// JSON kept on the device under `key`; null if missing or unreadable.
export function readStored(storage, key) {
  try {
    return JSON.parse(storage.getItem(key) ?? 'null')
  } catch {
    return null
  }
}

export function writeStored(storage, key, value) {
  try {
    storage.setItem(key, JSON.stringify(value))
  } catch {
    // Storage full or blocked: the choice holds until the app closes.
  }
}

// A stored `{ [path]: value }` with each value cleaned by `clean`, dropping those it
// empties (null); `{}` for anything else.
export function readPerPage(storage, key, clean) {
  const stored = readStored(storage, key)
  if (!stored || typeof stored !== 'object' || Array.isArray(stored)) return {}
  const pages = {}
  for (const [path, value] of Object.entries(stored)) {
    const kept = clean(value)
    if (kept !== null) pages[path] = kept
  }
  return pages
}
