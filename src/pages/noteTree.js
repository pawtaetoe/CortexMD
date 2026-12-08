import { plainPath } from '../vault/sides.js'

// Note paths as a nested tree: `a/b.md` holds the pages in `a/b/` (docs/01 §1, Sub-Pages).
// A folder with no note of its own, e.g. from another app, shows as a plain group.
// Each node: `{ key, path, title, icon, conflict, children }`; `path` is null for such a
// group, `conflict` as `listNotes` gives it.
export function buildNoteTree(items) {
  const root = []
  const nodes = new Map()
  const nodeAt = (key) => {
    let node = nodes.get(key)
    if (node) return node
    const slash = key.lastIndexOf('/')
    node = {
      key,
      path: null,
      title: plainPath(key.slice(slash + 1)),
      icon: null,
      conflict: null,
      children: [],
    }
    nodes.set(key, node)
    ;(slash < 0 ? root : nodeAt(key.slice(0, slash)).children).push(node)
    return node
  }
  for (const item of items) {
    const node = nodeAt(item.path.replace(/\.md$/, ''))
    node.path = item.path
    node.title = item.title
    node.icon = item.icon ?? null
    node.conflict = item.conflict ?? null
  }
  sortByTitle(root)
  return root
}

// `next`, a tree from `buildNoteTree`, with every node that reads as `prev`'s node at its key
// (sub-pages included) replaced by that node, so rows that didn't change keep their objects
// and skip rendering; `prev` itself when nothing changed.
export function shareNodes(prev, next) {
  const before = new Map(prev.map((node) => [node.key, node]))
  let unchanged = prev.length === next.length
  const shared = next.map((node, index) => {
    const old = before.get(node.key)
    const children = old ? shareNodes(old.children, node.children) : node.children
    if (old && children === old.children && sameNode(old, node)) {
      if (prev[index] !== old) unchanged = false
      return old
    }
    unchanged = false
    return children === node.children ? node : { ...node, children }
  })
  return unchanged ? prev : shared
}

const sameNode = (a, b) =>
  a.path === b.path &&
  a.title === b.title &&
  a.icon === b.icon &&
  (a.conflict === b.conflict ||
    (a.conflict !== null && b.conflict !== null && a.conflict.original === b.conflict.original))

const collator = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true })

function sortByTitle(nodes) {
  nodes.sort((a, b) => collator.compare(a.title, b.title) || a.key.localeCompare(b.key))
  for (const node of nodes) sortByTitle(node.children)
}

// Keys of the nodes holding `path`, outermost first: `a/b/c.md` gives `a`, `a/b`.
export function ancestorKeys(path) {
  const segments = path.replace(/\.md$/, '').split('/').slice(0, -1)
  return segments.map((_, index) => segments.slice(0, index + 1).join('/'))
}

// The pages directly inside `key` ('' for the top level) as `{ path, title }` from `titles`,
// in the sidebar's order; a folder with no note of its own is left out.
export function childPages(key, titles) {
  let nodes = buildNoteTree([...titles].map(([path, title]) => ({ path, title })))
  for (const step of key ? [...ancestorKeys(`${key}.md`), key] : []) {
    nodes = nodes.find((node) => node.key === step)?.children ?? []
  }
  return nodes.filter((node) => node.path).map(({ path, title }) => ({ path, title }))
}

// The pages holding `path`, outermost first, as `{ path, title }` from `titles` (path to
// title); a folder with no note of its own gives its name and a null `path`.
export function ancestorPages(path, titles) {
  return ancestorKeys(path).map((key) => {
    const page = `${key}.md`
    return titles.has(page)
      ? { path: page, title: titles.get(page) }
      : { path: null, title: plainPath(key.slice(key.lastIndexOf('/') + 1)) }
  })
}
