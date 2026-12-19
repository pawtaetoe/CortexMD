import { useCallback, useEffect, useRef, useState } from 'react'
import { GonePage, LoadFailed, LoadingView } from './StatusPages.jsx'
import { PasswordForm } from './PasswordForm.jsx'
import { PageTree } from './pageTree.js'
import { SharedView } from './SharedView.jsx'

// What the link's first answer decides: the password form (401), "This link no longer
// works" (404, nothing more said), or the shared pages.
export function stateAfter(error) {
  if (error?.locked) return { kind: 'locked' }
  if (error?.notFound) return { kind: 'gone' }
  return { kind: 'failed' }
}

// How long a tree read may take before the view treats it as failed.
export const TREE_TIMEOUT_MS = 20_000

// `promise`, or a rejection once `ms` pass with no answer.
function withinTime(promise, ms) {
  let timer
  const late = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error('The tree read took too long.')), ms)
  })
  return Promise.race([promise, late]).finally(() => clearTimeout(timer))
}

// The view's state after reading the link's page tree.
const readTree = (api) =>
  withinTime(api.tree(), TREE_TIMEOUT_MS).then(
    (answer) => ({ kind: 'ready', answer, tree: new PageTree(answer) }),
    stateAfter,
  )

// The whole page for one link, `api` null when the address names none.
export function LinkView({ api, identity }) {
  const [state, setState] = useState(() => (api ? { kind: 'loading' } : { kind: 'gone' }))
  // A background read of the tree failed: the open page stays, with a notice to try again.
  const [treeStale, setTreeStale] = useState(false)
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
  const refreshTree = useCallback(async () => {
    const next = await readLatest()
    if (!next) return
    setTreeStale(next.kind === 'failed')
    if (next.kind !== 'failed') setState(next)
  }, [readLatest])

  // A call from the open view found the session over or the link gone; a read still under way
  // started before that, so its answer is dropped.
  const onLost = useCallback((error) => {
    latestRead.current += 1
    setState(stateAfter(error))
  }, [])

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
          onLost={onLost}
        />
      )
  }
}
