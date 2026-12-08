// Records which components render in each React commit, through the hook React DevTools
// uses. Import this before anything imports `react-dom`, which looks for the hook once.
// - Walks only the parts of the tree React worked on, as DevTools does: a subtree whose
//   child fibers are the ones from the commit before was skipped.
// - Counts each component instance that ran (mounted, or updated with PerformedWork).

// React's fiber tags and flags (react-reconciler, ReactWorkTags.js and ReactFiberFlags.js).
const FUNCTION = 0
const CLASS = 1
const FORWARD_REF = 11
const SIMPLE_MEMO = 15
const COMPONENTS = new Set([FUNCTION, CLASS, FORWARD_REF, SIMPLE_MEMO])
const PERFORMED_WORK = 1

let listener = null

if (globalThis.__REACT_DEVTOOLS_GLOBAL_HOOK__) {
  throw new Error('A React DevTools hook is already installed; the recorder needs its own.')
}
const renderers = new Map()
globalThis.__REACT_DEVTOOLS_GLOBAL_HOOK__ = {
  supportsFiber: true,
  renderers,
  inject(renderer) {
    const id = renderers.size + 1
    renderers.set(id, renderer)
    return id
  },
  onCommitFiberRoot(_id, root) {
    listener?.(root)
  },
  onCommitFiberUnmount() {},
  onPostCommitFiberRoot() {},
  onScheduleFiberRoot() {},
  checkDCE() {},
}

const nameOf = (fiber) => {
  const type = fiber.type
  if (fiber.tag === FORWARD_REF) return type.displayName || type.render?.name || 'ForwardRef'
  return type?.displayName || type?.name || 'Anonymous'
}

// Adds every component under `fiber`, itself included, to `counts`: a subtree just mounted.
function countMounted(fiber, counts) {
  for (let node = fiber; node; node = node.sibling) {
    if (COMPONENTS.has(node.tag)) add(counts, nameOf(node))
    countMounted(node.child, counts)
  }
}

// Adds the components React rendered under `next` (the committed fiber) to `counts`.
function countUpdated(next, counts) {
  const prev = next.alternate
  if (!prev) {
    if (COMPONENTS.has(next.tag)) add(counts, nameOf(next))
    countMounted(next.child, counts)
    return
  }
  if (COMPONENTS.has(next.tag) && next.flags & PERFORMED_WORK) add(counts, nameOf(next))
  if (next.child === prev.child) return
  for (let child = next.child; child; child = child.sibling) countUpdated(child, counts)
}

const add = (counts, name) => counts.set(name, (counts.get(name) ?? 0) + 1)

// Starts recording; `stop()` returns `{ commits, components }`, components a Map of name to
// how many instances rendered across those commits.
export function record() {
  if (!renderers.size) {
    throw new Error('react-dom loaded before the recorder; import the recorder first.')
  }
  const components = new Map()
  let commits = 0
  listener = (root) => {
    commits += 1
    const current = root.current
    // The first commit of a root has no tree before it.
    if (!current.alternate) countMounted(current.child, components)
    else countUpdated(current, components)
  }
  return {
    stop() {
      listener = null
      return { commits, components }
    },
  }
}
