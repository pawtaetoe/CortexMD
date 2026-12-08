import { githubBriefs, onGitHubChanged } from './github.js'

// What `[[gh:…]]` chips show, read from the mirror in batches and kept for every editor; read
// again whenever the mirror changes, so chips follow refreshes and queued edits.

// Issue → brief, or null when the mirror doesn't hold it; absent until asked.
const briefs = new Map()
const listeners = new Set()
let wanted = new Set()
let flushing = null
let watching = false

// The brief for `issue`: undefined until read, null if it isn't mirrored. Reads it if unknown.
export function briefOf(issue) {
  if (!briefs.has(issue)) want([issue])
  return briefs.get(issue)
}

// Calls `listener()` after briefs change; returns a function that stops it.
export function onBriefs(listener) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

// Forgets every brief and listens afresh, as tests start.
export function resetBriefs() {
  briefs.clear()
  wanted = new Set()
  flushing = null
  watching = false
}

function want(issues) {
  watch()
  for (const issue of issues) wanted.add(issue)
  // One read for every chip a render asks for.
  flushing ??= Promise.resolve().then(flush)
}

async function flush() {
  const issues = [...wanted]
  wanted = new Set()
  flushing = null
  if (issues.length === 0) return
  // Asked once, so a failed read doesn't ask again on every render.
  for (const issue of issues) if (!briefs.has(issue)) briefs.set(issue, undefined)
  try {
    const found = await githubBriefs(issues)
    issues.forEach((issue, at) => briefs.set(issue, found[at] ?? null))
  } catch {
    // No vault or mirror: chips stay plain.
    for (const issue of issues) briefs.set(issue, null)
  }
  for (const listener of listeners) listener()
}

function watch() {
  if (watching) return
  watching = true
  onGitHubChanged(() => want([...briefs.keys()])).catch(() => {
    watching = false
  })
}
