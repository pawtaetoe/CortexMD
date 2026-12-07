import { readStored, writeStored } from '../vault/deviceStore.js'

// Pages opened lately, for the palette's empty query: per vault and per device, so the
// notes' files never change for them. The page open now is never among them.
export const RECENT_PAGES = 5
const keyFor = (root) => `cortexmd.recent:${root}`

// The recent paths of the vault at `root`, most recent first.
export function loadRecents(root, storage = window.localStorage) {
  const recents = readStored(storage, keyFor(root))
  if (!Array.isArray(recents)) return []
  const paths = recents.filter((path) => typeof path === 'string')
  return [...new Set(paths)].slice(0, RECENT_PAGES)
}

export function saveRecents(root, recents, storage = window.localStorage) {
  writeStored(storage, keyFor(root), recents)
}

// `recents` once `to` opens in place of `left` (null: none was open). A `left` missing from
// the listed `paths` (a Set) is not kept: another app deleted or moved it.
export function recentsAfterVisit(recents, left, to, paths) {
  const others = recents.filter((path) => path !== left && path !== to)
  const kept = left && left !== to && paths.has(left)
  return (kept ? [left, ...others] : others).slice(0, RECENT_PAGES)
}

// The listed notes for `recents`, most recent first, leaving out the page at `openPath`.
export function recentNotes(recents, items, openPath) {
  const byPath = new Map(items.map((item) => [item.path, item]))
  return recents
    .filter((path) => path !== openPath)
    .map((path) => byPath.get(path))
    .filter(Boolean)
}
