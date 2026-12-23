import { useId } from 'react'
import { PageLink } from './PageLink.jsx'
import { problemText } from './problems.js'
import { INPUT, MUTED, QUIET_BUTTON } from './styles.js'

// Search within the shared pages (docs/06 §10, What It Shows); with nothing typed it shows
// `children`, the page tree. A pending search keeps the results before it, fully shown.
// - `search`: from `useSearch`, so the query outlives this panel.
export function SearchPanel({ search, onOpen, inputRef, children }) {
  const { query, setQuery, wanted, answer, retry } = search
  const field = useId()

  return (
    <div className="flex flex-col gap-3">
      <label htmlFor={field} className="sr-only">
        Search these pages
      </label>
      {/* The "/" hint shows on wider screens until the field is in use. */}
      <div className="relative">
        <input
          ref={inputRef}
          id={field}
          type="search"
          enterKeyHint="search"
          autoComplete="off"
          placeholder="Search these pages"
          aria-keyshortcuts="/"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          className={`peer ${INPUT} md:pr-9`}
        />
        <kbd
          aria-hidden="true"
          className="pointer-events-none absolute top-1/2 right-3 hidden -translate-y-1/2 rounded border border-stone-300 px-1.5 font-sans text-xs text-stone-500 peer-focus:hidden peer-[:not(:placeholder-shown)]:hidden md:block dark:border-stone-700 dark:text-stone-400"
        >
          /
        </kbd>
      </div>
      {!wanted ? (
        children
      ) : (
        <SearchResults answer={answer} query={wanted} onOpen={onOpen} onRetry={retry} />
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
              {/* On the title, not the link, so the tooltip isn't read out after the snippet. */}
              <span
                title={hit.title}
                className="block truncate text-[0.9375rem] font-medium text-stone-800 dark:text-stone-100"
              >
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
