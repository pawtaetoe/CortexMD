import { useEffect, useState } from 'react'
import { PageContent } from './PageContent.jsx'
import { problemText } from './problems.js'
import { MUTED, PRIMARY_BUTTON } from './styles.js'
import { withinTime } from './withinTime.js'

// One page of the link: its file read once it opens, then shown by `PageContent`.
// - `change`: the last live update, `{ paths }` (null: anything).
export function PageView(props) {
  const { api, path, tree, onOpen, reloadTree, onLost } = props
  // 'loading', `{ loaded }`, 'missing', or `{ error }`.
  const [state, setState] = useState('loading')
  const [attempt, setAttempt] = useState(0)

  useEffect(() => {
    let live = true
    withinTime(api.page(path)).then(
      (loaded) => live && setState({ loaded }),
      (error) => {
        if (!live) return
        if (error?.locked) return onLost(error)
        // A page gone and a link gone answer alike: the tree tells them apart.
        if (error?.notFound) {
          setState('missing')
          reloadTree()
          return
        }
        setState({ error })
      },
    )
    return () => {
      live = false
    }
  }, [api, path, attempt, onLost, reloadTree])

  if (state === 'loading') return <PageSkeleton />
  if (state === 'missing') {
    return (
      <PageMessage title="This page isn’t here anymore">
        <button type="button" onClick={() => onOpen(tree.rootPath)} className={PRIMARY_BUTTON}>
          Open {tree.titles.get(tree.rootPath)}
        </button>
      </PageMessage>
    )
  }
  if (state.error) {
    return (
      <PageMessage title="Couldn’t open this page" text={problemText(state.error)}>
        <button
          type="button"
          onClick={() => {
            setState('loading')
            setAttempt((count) => count + 1)
          }}
          className={PRIMARY_BUTTON}
        >
          Try again
        </button>
      </PageMessage>
    )
  }
  return <PageContent {...props} loaded={state.loaded} />
}

function PageMessage({ title, text, children }) {
  return (
    <div role="alert" className="mx-auto max-w-(--note-width) px-6 pt-16">
      <h1 className="text-xl font-semibold">{title}</h1>
      {text && <p className={`mt-2 ${MUTED}`}>{text}</p>}
      <div className="mt-6">{children}</div>
    </div>
  )
}

// The page's shape while its text comes: title and lines, still.
export const PageSkeleton = () => (
  <div
    aria-busy="true"
    aria-label="Loading page"
    className="mx-auto max-w-(--note-width) px-6 pt-14"
  >
    <div aria-hidden="true">
      <div className="h-9 w-1/2 rounded-md bg-stone-100 dark:bg-stone-800" />
      <div className="mt-8 h-4 w-full rounded bg-stone-100 dark:bg-stone-800" />
      <div className="mt-3 h-4 w-5/6 rounded bg-stone-100 dark:bg-stone-800" />
    </div>
  </div>
)
