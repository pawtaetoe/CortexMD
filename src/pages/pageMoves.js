import { isSpaceSide, sideOf } from '../vault/sides.js'

// Moving pages between parents (docs/01 §1, Sub-Pages): where a page may go, and the move.
// Paths compare case-insensitively, as the vault does.

const slug = (path) => path.replace(/\.md$/, '').toLowerCase()

// Whether `path` is `page` or one of its sub-pages, at any depth.
export function isWithin(path, page) {
  const inner = slug(path)
  const outer = slug(page)
  return inner === outer || inner.startsWith(`${outer}/`)
}

// The page holding `path` (`a/b.md` gives `a.md`), or null at the top level.
export function parentOf(path) {
  const name = path.replace(/\.md$/, '')
  const slash = name.lastIndexOf('/')
  return slash < 0 ? null : `${name.slice(0, slash)}.md`
}

// Whether `page` may move inside `parent` (null: the top level of `side`, the page's own
// when left out): never into itself or its sub-pages, not where it already is, and never
// between a space and anything else (docs/06 §6: Make into a space… does that).
export function canMoveTo(page, parent, side = sideOf(page)) {
  const from = sideOf(page)
  const to = parent === null ? side : sideOf(parent)
  if (from !== to && (isSpaceSide(from) || isSpaceSide(to))) return false
  if (parent !== null && isWithin(parent, page)) return false
  if (parent === null && side !== from) return true
  const current = parentOf(page)
  return (current === null ? null : slug(current)) !== (parent === null ? null : slug(parent))
}

// Where `path` is after `moves` (`[{ from, to }]`): `path` itself if it did not move.
export function movedPath(path, moves) {
  return moves.find((move) => move.from === path)?.to ?? path
}

// Maps a sidebar row key to where it is after `moves`: a page by its path, a folder with no
// page of its own (`a/b`) by the nearest moved page holding it. Built once for all rows.
export function keyMover(moves) {
  const pages = new Map(moves.map(({ from, to }) => [from, to]))
  const name = (path) => path.replace(/\.md$/, '')
  const holders = new Map(moves.map(({ from, to }) => [name(from), name(to)]))
  return (key) => {
    const page = pages.get(key)
    if (page !== undefined) return page
    for (let end = key.lastIndexOf('/'); end > 0; end = key.lastIndexOf('/', end - 1)) {
      const holder = holders.get(key.slice(0, end))
      if (holder !== undefined) return holder + key.slice(end)
    }
    return key
  }
}

// The `moves` the launch renames made (vault.js `vaultInfo().renamed`: pages with `.md`,
// folders without, in the order made), found from the listed `paths` after them. Names
// compare exactly: a renamed page may differ from one that kept its name only in case.
export function movesFromRenames(paths, renamed) {
  const rules = renamed
    .map(({ from, to }) => ({ from: from.replace(/\.md$/, ''), to: to.replace(/\.md$/, '') }))
    .reverse()
  return paths.flatMap((path) => {
    let name = path.replace(/\.md$/, '')
    for (const { from, to } of rules) {
      if (name === to || name.startsWith(`${to}/`)) name = from + name.slice(to.length)
    }
    const from = `${name}.md`
    return from === path ? [] : [{ from, to: path }]
  })
}

// Per-page device state `{ [path]: value }` (fonts, folds) kept with its pages:
// - after `moves`, so each value stays with its page;
// - without `page` and its sub-pages, so none lands on a later page at their path;
// - with only the listed `paths` (a Set), dropping pages another app deleted or moved.
export function keyedAfterMoves(pages, moves) {
  return Object.fromEntries(
    Object.entries(pages).map(([path, value]) => [movedPath(path, moves), value]),
  )
}

export function keyedWithout(pages, page) {
  return Object.fromEntries(Object.entries(pages).filter(([path]) => !isWithin(path, page)))
}

export function keyedListed(pages, paths) {
  const kept = Object.entries(pages).filter(([path]) => paths.has(path))
  return kept.length === Object.keys(pages).length ? pages : Object.fromEntries(kept)
}

// Per-page device path lists (pins, recents) kept with their pages, as for `keyed*` above.
export function pathsAfterMoves(paths, moves) {
  return paths.map((path) => movedPath(path, moves))
}

export function pathsWithout(paths, page) {
  return paths.filter((path) => !isWithin(path, page))
}

export function pathsListed(paths, listed) {
  return paths.every((path) => listed.has(path)) ? paths : paths.filter((path) => listed.has(path))
}

// Moves `page` with its sub-pages to the Bin.
// - `open`: as for `relocatePage`. If the note being edited is in it, its edits are saved
//   first and it saves nothing after, as its file is gone; the caller closes it.
// - `api`: `{ readNote, binPage }` from vault.js.
// Resolves once binned; rejects as `binPage` does, or with UNSAVED_EDITS.
export async function discardPage(page, open, api) {
  const bin = async (editing) => {
    const base = editing && open.path === page ? editing : await api.readNote(page)
    await api.binPage(page, base)
  }
  if (!open?.saver || !isWithin(open.path, page)) return bin(null)
  await open.saver.exclusive(async (base) => {
    await bin(base)
    open.saver.close()
    return base
  })
}

// Moves `page` with its sub-pages inside `parent` (null: the top level of `side`, the
// page's own when left out).
// - `open`: `{ path, saver, retarget(path) }` of the note being edited, or null. Its saves
//   wait meanwhile; if it moved, later saves go to its new path, so none lands on the old
//   one. If it is `page`, the move starts from its base.
// - `api`: `{ readNote, movePage }` from vault.js.
// Resolves as `movePage` does, to `{ moves, notice }`; rejects as it does, or with
// UNSAVED_EDITS.
export async function relocatePage(page, parent, open, api, side) {
  const move = async (editing) => {
    const base = editing && open.path === page ? editing : await api.readNote(page)
    return api.movePage(page, base, parent, side)
  }
  if (!open?.saver) return move(null)
  let moved = { moves: [], notice: null }
  await open.saver.exclusive(async (base) => {
    moved = await move(base)
    const now = movedPath(open.path, moved.moves)
    if (now !== open.path) open.retarget(now)
    // The note keeps the base it had: a save merges with any links the move rewrote.
    return base
  })
  return moved
}
