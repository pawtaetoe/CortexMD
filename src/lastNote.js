// Before vaults could be switched, one key held the last note.
const OLD_KEY = 'cortexmd.lastNote'
const keyFor = (root) => `${OLD_KEY}:${root}`

// Remembers the open note (null when none) for the next time the vault at `root` opens.
export function rememberNote(path, root, storage = window.localStorage) {
  try {
    if (path) storage.setItem(keyFor(root), path)
    else storage.removeItem(keyFor(root))
    storage.removeItem(OLD_KEY)
  } catch {
    // Storage full or blocked: the vault just opens without a note.
  }
}

// The note remembered for the vault at `root` follows `moves` (`[{ from, to }]`).
export function rememberedAfterMoves(root, moves, storage = window.localStorage) {
  try {
    const path = storage.getItem(keyFor(root))
    const moved = moves.find((move) => move.from === path)
    if (moved) storage.setItem(keyFor(root), moved.to)
  } catch {
    // Storage blocked: the vault just opens without a note.
  }
}

// The note open when the vault at `root` was last left, if it is still in `items`. The
// first vault to ask takes the old key's note: before switching there was only one.
export function noteToReopen(items, root, storage = window.localStorage) {
  let path
  try {
    path = storage.getItem(keyFor(root))
    const legacy = storage.getItem(OLD_KEY)
    if (legacy !== null) {
      storage.removeItem(OLD_KEY)
      path ??= legacy
    }
  } catch {
    return null
  }
  return items.find((item) => item.path === path) ?? null
}
