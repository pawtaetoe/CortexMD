const KEY = 'cortexmd.lastNote'

// Remembers the open note (null when none) for the next launch.
export function rememberNote(path, storage = window.localStorage) {
  try {
    if (path) storage.setItem(KEY, path)
    else storage.removeItem(KEY)
  } catch {
    // Storage full or blocked: the next launch just starts without a note.
  }
}

// The note open when the app last closed, if it is still in `items`.
export function noteToReopen(items, storage = window.localStorage) {
  let path
  try {
    path = storage.getItem(KEY)
  } catch {
    return null
  }
  return items.find((item) => item.path === path) ?? null
}
