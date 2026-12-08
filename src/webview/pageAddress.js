// The open page lives in the address's fragment, `#<path>`, so reloading keeps it, Back
// returns to the page before, and the server never sees it.

export function pathFromHash(hash) {
  const raw = hash.replace(/^#/, '')
  if (!raw) return null
  try {
    return decodeURIComponent(raw)
  } catch {
    return null
  }
}

export const hashFor = (path) => `#${encodeURIComponent(path)}`

// The page to show for `hash`: the one it names if the link shows it, else the shared page.
export function pageFor(hash, tree) {
  const path = pathFromHash(hash)
  return path !== null && tree.has(path) ? path : tree.rootPath
}
