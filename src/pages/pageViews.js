import { readPerPage, writeStored } from '../vault/deviceStore.js'

// How each page with sub-pages shows: as its Document, or its sub-pages as a Table or a
// Kanban board (docs/03 §4 item 3). Kept per vault on the device, like folds and pins, so
// the notes' files never change for it.
export const VIEWS = [
  { id: 'document', label: 'Document' },
  { id: 'table', label: 'Table' },
  { id: 'kanban', label: 'Kanban' },
]

const keyFor = (root) => `cortexmd.views:${root}`
const SHOWN_APART = new Set(['table', 'kanban'])

// The view per page of the vault at `root`: `{ [path]: 'table' | 'kanban' }`; Document is
// the default, so it is never stored.
export function loadViews(root, storage = window.localStorage) {
  return readPerPage(storage, keyFor(root), (view) => (SHOWN_APART.has(view) ? view : null))
}

export function saveViews(root, pages, storage = window.localStorage) {
  writeStored(storage, keyFor(root), pages)
}

// `pages` with `path` shown as `view`.
export function viewsWith(pages, path, view) {
  const others = { ...pages }
  delete others[path]
  return SHOWN_APART.has(view) ? { ...others, [path]: view } : others
}

// The view after `view` for the palette's Toggle Table/Kanban: Document, Table, Kanban, round.
export function nextView(view) {
  const at = VIEWS.findIndex((option) => option.id === view)
  return VIEWS[(at + 1) % VIEWS.length].id
}

// Whether the page at `path` has sub-pages among `titles`' paths (docs/01 §1).
export function hasSubPages(path, titles) {
  if (!path) return false
  const folder = `${path.replace(/\.md$/, '')}/`
  for (const other of titles.keys()) if (other.startsWith(folder)) return true
  return false
}
