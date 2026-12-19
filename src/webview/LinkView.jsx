import { useCallback, useEffect, useState } from 'react'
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

// The view's state after reading the link's page tree.
const readTree = (api) =>
  api.tree().then((answer) => ({ kind: 'ready', answer, tree: new PageTree(answer) }), stateAfter)

// The whole page for one link, `api` null when the address names none.
export function LinkView({ api, identity }) {
  const [state, setState] = useState(() => (api ? { kind: 'loading' } : { kind: 'gone' }))
  // A background read of the tree failed: the open page stays, with a notice to try again.
  const [treeStale, setTreeStale] = useState(false)

  useEffect(() => {
    if (!api) return undefined
    let live = true
    readTree(api).then((next) => live && setState(next))
    return () => {
      live = false
    }
  }, [api])

  // Read again after unlocking or from the failed view; answers the state it set.
  const loadTree = useCallback(async () => {
    const next = await readTree(api)
    setState(next)
    return next
  }, [api])

  // Read again from the open view, after a page is made, binned or changed elsewhere. Only a
  // locked or gone link leaves the view, so a server blip can't lose the open page's edits.
  const refreshTree = useCallback(async () => {
    const next = await readTree(api)
    setTreeStale(next.kind === 'failed')
    if (next.kind !== 'failed') setState(next)
  }, [api])

  // A call from the open view found the session over or the link gone.
  const onLost = useCallback((error) => setState(stateAfter(error)), [])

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
