// A seeded page list shaped like the vault benchmark's (crates/vault-core/examples/bench):
// 1% of pages at the top level, the rest nested under an earlier page, up to 5 deep.
// Each item: `{ path, title }`, as `list_notes` gives it; some carry an icon.
const TOP_LEVEL_PER_MILLE = 10
const MAX_DEPTH = 5
const ICON_PERCENT = 5
const WORDS = [
  'sync',
  'merge',
  'meeting',
  'roadmap',
  'editor',
  'sidebar',
  'release',
  'journal',
  'budget',
  'review',
  'server',
  'layout',
  'palette',
  'plan',
  'notes',
  'draft',
]

// Mulberry32: small, fast and good enough to spread pages about.
function random(seed) {
  let state = seed >>> 0
  return () => {
    state = (state + 0x6d2b79f5) >>> 0
    let value = state
    value = Math.imul(value ^ (value >>> 15), value | 1)
    value ^= value + Math.imul(value ^ (value >>> 7), value | 61)
    return ((value ^ (value >>> 14)) >>> 0) / 4294967296
  }
}

// `count` pages, the same ones for the same `seed`.
export function vaultPages(count, seed = 0x5eedc0de) {
  const next = random(seed)
  const pick = (list) => list[Math.floor(next() * list.length)]
  const topLevel = Math.max(1, Math.floor((count * TOP_LEVEL_PER_MILLE) / 1000))
  // Each page's folder key (its path without `.md`) and depth, for nesting later ones.
  const parents = []
  const items = []
  for (let index = 0; index < count; index++) {
    const title = `${pick(WORDS)} ${pick(WORDS)} ${index}`
    const name = title.replaceAll(' ', '-')
    let key = name
    let depth = 1
    if (index >= topLevel) {
      // Retries keep nesting under the depth limit.
      let parent = pick(parents)
      while (parent.depth >= MAX_DEPTH) parent = pick(parents)
      key = `${parent.key}/${name}`
      depth = parent.depth + 1
    }
    parents.push({ key, depth })
    const item = { path: `${key}.md`, title }
    if (next() * 100 < ICON_PERCENT) item.icon = '📄'
    items.push(item)
  }
  return items
}
