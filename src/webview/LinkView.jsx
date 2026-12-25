import { useCallback, useEffect, useRef, useState } from 'react'
import { GonePage, LoadFailed, LoadingView } from './StatusPages.jsx'
import { PasswordForm } from './PasswordForm.jsx'
import { PageTree } from './pageTree.js'
import { SharedView } from './SharedView.jsx'
import { READ_TIMEOUT_MS, withinTime } from './withinTime.js'

// What the link's first answer decides: the password form (401), "This link no longer
// works" (404, nothing more said), or the shared pages.
export function stateAfter(error) {
  if (error?.locked) return { kind: 'locked' }
  if (error?.notFound) return { kind: 'gone' }
  return { kind: 'failed' }
}

// How long a tree read may take before the view treats it as failed.
export const TREE_TIMEOUT_MS = READ_TIMEOUT_MS

// The view's state after reading the link's page tree.
const readTree = (api) =>
  withinTime(api.tree(), TREE_TIMEOUT_MS).then(
    (answer) => ({ kind: 'ready', answer, tree: new PageTree(answer) }),
    stateAfter,
  )

// `state` with the page `made` in its tree, unless the tree already has it.
function withPage(state, made) {
  if (state.kind !== 'ready' || state.tree.has(made.path)) return state
  const answer = { ...state.answer, pages: [...state.answer.pages, { icon: null, ...made }] }
  return { ...state, answer, tree: new PageTree(answer) }
}

// Whether every line of `mine` is in `body`, in order.
function holdsLines(body, mine) {
  const wanted = mine.split('\n').filter((line) => line.trim())
  let found = 0
  for (const line of body.split('\n')) if (line === wanted[found]) found += 1
  return found === wanted.length
}

// The whole page for one link, `api` null when the address names none.
export function LinkView({ api, identity }) {
  const [state, setState] = useState(() => (api ? { kind: 'loading' } : { kind: 'gone' }))
  // A background read of the tree failed: the open page stays, with a notice to try again.
  const [treeStale, setTreeStale] = useState(false)
  // Text no save stored. Held here, so opening another page or unlocking again keeps it: it
  // goes only once a save of its page holds it all, or on Dismiss.
  const [unsaved, setUnsaved] = useState([])
  const keepUnsaved = useCallback(
    (kept) => setUnsaved((now) => [...now, { id: (now.at(-1)?.id ?? 0) + 1, ...kept }]),
    [],
  )
  const dropStored = useCallback((path, body) => {
    const stored = (kept) => kept.path === path && holdsLines(body, kept.mine)
    setUnsaved((now) => (now.some(stored) ? now.filter((kept) => !stored(kept)) : now))
  }, [])
  // Reads overlap (live changes, a page made or binned): each takes the next number, and only
  // the newest one's answer is applied, so a slow older answer can't bring back stale pages.
  const latestRead = useRef(0)

  // Reads the tree, answering its state, or null when a newer read or loss has replaced it.
  const readLatest = useCallback(async () => {
    latestRead.current += 1
    const read = latestRead.current
    const next = await readTree(api)
    return read === latestRead.current ? next : null
  }, [api])

  useEffect(() => {
    if (!api) return undefined
    let live = true
    readLatest().then((next) => live && next && setState(next))
    return () => {
      live = false
    }
  }, [api, readLatest])

  // Read again after unlocking or from the failed view; answers the state it set, or undefined
  // when a newer read replaced it.
  const loadTree = useCallback(async () => {
    const next = await readLatest()
    if (!next) return undefined
    setState(next)
    return next
  }, [readLatest])

  // Read again from the open view, after a page is made, binned or changed elsewhere. Only a
  // locked or gone link leaves the view, so a server blip can't lose the open page's edits.
  // - `made`: a page just made, `{ path, title, parent }`. It joins the tree shown even when
  //   this read fails or a newer one is still under way, so opening it never shows the root.
  const refreshTree = useCallback(
    async (made) => {
      const next = await readLatest()
      if (next) {
        setTreeStale(next.kind === 'failed')
        if (next.kind !== 'failed') setState(next)
      }
      if (made) setState((now) => withPage(now, made))
    },
    [readLatest],
  )

  // A call from the open view found the session over or the link gone; a read still under way
  // started before that, so its answer is dropped.
  const onLost = useCallback((error) => {
    latestRead.current += 1
    setState(stateAfter(error))
  }, [])

  // It goes with the tab. A link that is gone has nowhere left to put it.
  const asks = unsaved.length > 0 && state.kind !== 'gone'
  useEffect(() => {
    if (!asks) return undefined
    const ask = (event) => event.preventDefault()
    window.addEventListener('beforeunload', ask)
    return () => window.removeEventListener('beforeunload', ask)
  }, [asks])

  switch (state.kind) {
    case 'loading':
      return <LoadingView />
    case 'locked':
      return <PasswordForm api={api} onUnlocked={loadTree} />
    case 'gone':
      return <GonePage />
    case 'failed':
      return <LoadFailed onRetry={loadTree} />
    default:
      return (
        <SharedView
          api={api}
          identity={identity}
          owner={state.answer.owner}
          level={state.answer.level}
          tree={state.tree}
          reloadTree={refreshTree}
          treeStale={treeStale}
          unsaved={unsaved}
          onUnsaved={keepUnsaved}
          onStored={dropStored}
          onDismissUnsaved={(id) => setUnsaved((now) => now.filter((each) => each.id !== id))}
          onLost={onLost}
        />
      )
  }
}
