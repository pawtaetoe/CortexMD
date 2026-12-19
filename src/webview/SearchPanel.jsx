import { useEffect, useId, useState } from 'react'
import { PageLink } from './PageLink.jsx'
import { problemText } from './problems.js'
import { INPUT, MUTED, QUIET_BUTTON } from './styles.js'

// Pause after typing before searching.
const SEARCH_DELAY_MS = 250

// Search within the shared pages (docs/06 §10, What It Shows); with nothing typed it shows
// `children`, the page tree. A pending search keeps the results before it, fully shown.
export function SearchPanel({ api, onOpen, onLost, inputRef, children }) {
  const [query, setQuery] = useState('')
  // `{ query, hits }` last shown, `{ query, error }` after a failure, or null.
  const [answer, setAnswer] = useState(null)
  const [attempt, setAttempt] = useState(0)
  const field = useId()
  const wanted = query.trim()

  useEffect(() => {
    if (!wanted) return undefined
    let live = true
    const timer = setTimeout(async () => {
      try {
        const hits = await api.search(wanted)
        if (live) setAnswer({ query: wanted, hits })
      } catch (error) {
        if (!live) return
        if (error?.locked || error?.notFound) onLost(error)
        else setAnswer({ query: wanted, error })
      }
    }, SEARCH_DELAY_MS)
    return () => {
      live = false
      clearTimeout(timer)
    }
  }, [api, wanted, attempt, onLost])

  return (
    <div className="flex flex-col gap-3">
      <label htmlFor={field} className="sr-only">
        Search these pages
      </label>
      <input
        ref={inputRef}
        id={field}
        type="search"
        enterKeyHint="search"
        autoComplete="off"
        placeholder="Search these pages"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        className={INPUT}
      />
      {!wanted ? (
        children
      ) : (
        <SearchResults
          answer={answer}
          query={wanted}
          onOpen={onOpen}
          onRetry={() => setAttempt((count) => count + 1)}
        />
      )}
    </div>
  )
}

function SearchResults({ answer, query, onOpen, onRetry }) {
  if (!answer) {
    return (
      <p role="status" className={`px-1 text-sm ${MUTED}`}>
        Searching…
      </p>
    )
  }
  if (answer.error) {
    return (
      <div role="alert" className="px-1 text-sm text-red-700 dark:text-red-300">
        <p>
          <span aria-hidden="true">⚠ </span>
          {problemText(answer.error)}
        </p>
        <button type="button" onClick={onRetry} className={`${QUIET_BUTTON} -ml-3`}>
          Try again
        </button>
      </div>
    )
  }
  if (answer.hits.length === 0) {
    return (
      <p role="status" className={`px-1 text-sm ${MUTED}`}>
        No pages match “{answer.query}”. Try other words.
      </p>
    )
  }
  return (
    <div>
      <p role="status" className="sr-only">
        {answer.query === query
          ? `${answer.hits.length} ${answer.hits.length === 1 ? 'page' : 'pages'} found`
          : ''}
      </p>
      <ul className="space-y-0.5">
        {answer.hits.map((hit) => (
          <li key={hit.path}>
            <PageLink
              path={hit.path}
              onOpen={onOpen}
              className="block min-h-11 w-full rounded-lg px-2 py-2 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-500 dark:hover:bg-stone-800/60"
            >
              <span className="block truncate text-[0.9375rem] font-medium text-stone-800 dark:text-stone-100">
                {hit.title}
              </span>
              {hit.snippet && (
                <span className={`mt-0.5 line-clamp-2 block text-sm ${MUTED}`}>{hit.snippet}</span>
              )}
            </PageLink>
          </li>
        ))}
      </ul>
    </div>
  )
}
