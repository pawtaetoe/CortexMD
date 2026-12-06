import { isWithin, movedPath } from './pageMoves.js'

// Pages opened lately, for the palette's empty query: per vault and per device, so the
// notes' files never change for them. The page open now is never among them.
export const RECENT_PAGES = 5
const keyFor = (root) => `cortexmd.recent:${root}`

// The recent paths of the vault at `root`, most recent first.
export function loadRecents(root, storage = window.localStorage) {
  try {
    const recents = JSON.parse(storage.getItem(keyFor(root)) ?? '[]')
    if (!Array.isArray(recents)) return []
    const paths = recents.filter((path) => typeof path === 'string')
    return [...new Set(paths)].slice(0, RECENT_PAGES)
  } catch {
    return []
  }
}

export function saveRecents(root, recents, storage = window.localStorage) {
  try {
    storage.setItem(keyFor(root), JSON.stringify(recents))
  } catch {
    // Storage full or blocked: the list holds until the app closes.
  }
}

// `recents` once `to` opens in place of `left` (null: none was open). A `left` missing from
// the listed `paths` (a Set) is not kept: another app deleted or moved it.
export function recentsAfterVisit(recents, left, to, paths) {
  const others = recents.filter((path) => path !== left && path !== to)
  const kept = left && left !== to && paths.has(left)
  return (kept ? [left, ...others] : others).slice(0, RECENT_PAGES)
}

// `recents` after `moves` (`[{ from, to }]`), so a page stays recent where it went.
export function recentsAfterMoves(recents, moves) {
  return recents.map((path) => movedPath(path, moves))
}

// `recents` without `page` and its sub-pages, as they went to the Bin.
export function recentsWithout(recents, page) {
  return recents.filter((path) => !isWithin(path, page))
}

// `recents` with only the listed `paths` (a Set), so a page deleted or moved by another app
// leaves nothing behind for a later page at its path.
export function recentsListed(recents, paths) {
  return recents.every((path) => paths.has(path))
    ? recents
    : recents.filter((path) => paths.has(path))
}

// The listed notes for `recents`, most recent first, leaving out the page at `openPath`.
export function recentNotes(recents, items, openPath) {
  const byPath = new Map(items.map((item) => [item.path, item]))
  return recents
    .filter((path) => path !== openPath)
    .map((path) => byPath.get(path))
    .filter(Boolean)
}
