import { readPerPage, writeStored } from '../vault/deviceStore.js'

// Folded H1–H3 sections (docs/03 §3), per vault and per device: a view state, so the
// notes' files never change for it. Each page lists its folded headings' keys (see
// `headingKeys` in editor/extensions/headingFolds.js).
const keyFor = (root) => `cortexmd.folds:${root}`

// Folded heading keys per page of the vault at `root`: `{ [path]: string[] }`.
export function loadFolds(root, storage = window.localStorage) {
  return readPerPage(storage, keyFor(root), (keys) => {
    const clean = Array.isArray(keys) ? keys.filter((key) => typeof key === 'string') : []
    return clean.length ? clean : null
  })
}

export function saveFolds(root, pages, storage = window.localStorage) {
  writeStored(storage, keyFor(root), pages)
}

// `pages` with `path`'s folded headings set to `keys`; none drops the page.
export function foldsWith(pages, path, keys) {
  const others = { ...pages }
  delete others[path]
  return keys.length ? { ...others, [path]: keys } : others
}
