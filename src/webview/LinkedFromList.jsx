import { useEffect, useState } from 'react'
import { PageLink } from './PageLink.jsx'
import { problemText } from './problems.js'
import { MUTED, QUIET_BUTTON } from './styles.js'

// The pages inside the link that link to this one, quoting the projected text, so a hidden
// page never shows (docs/06 §10, Decided Defaults 22). `change` reloads it.
export function LinkedFromList({ api, path, change, onOpen }) {
  // `{ hits }`, `{ error }`, or null while the first answer comes.
  const [answer, setAnswer] = useState(null)
  const [attempt, setAttempt] = useState(0)
  // Try again was pressed and its answer hasn't come: the error stays, its button busy.
  const [retrying, setRetrying] = useState(false)

  useEffect(() => {
    let live = true
    const settle = (next) => {
      if (!live) return
      setAnswer(next)
      setRetrying(false)
    }
    api.linkedFrom(path).then(
      (hits) => settle({ hits }),
      (error) => settle({ error }),
    )
    return () => {
      live = false
    }
  }, [api, path, change, attempt])

  if (!answer || answer.hits?.length === 0) return null
  return (
    <section
      aria-labelledby="linked-from"
      className="mt-16 border-t border-stone-200 pt-6 dark:border-stone-800"
    >
      <h2 id="linked-from" className={`text-sm font-medium ${MUTED}`}>
        Linked from
      </h2>
      {answer.error ? (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-300">
          <span aria-hidden="true">⚠ </span>
          {problemText(answer.error)}{' '}
          <button
            type="button"
            onClick={() => {
              setRetrying(true)
              setAttempt((count) => count + 1)
            }}
            disabled={retrying}
            aria-busy={retrying || undefined}
            className={`${QUIET_BUTTON} -ml-1`}
          >
            {retrying ? 'Trying again…' : 'Try again'}
          </button>
        </p>
      ) : (
        <ul className="mt-2 space-y-1">
          {answer.hits.map((hit) => (
            <li key={hit.path}>
              <PageLink
                path={hit.path}
                onOpen={onOpen}
                className="block min-h-11 w-full rounded-lg px-3 py-2 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-500 dark:hover:bg-stone-800/60"
              >
                <span className="block font-medium text-stone-800 dark:text-stone-100">
                  {hit.title}
                </span>
                {hit.snippet && (
                  <span className={`mt-0.5 line-clamp-2 block text-sm ${MUTED}`}>
                    {hit.snippet}
                  </span>
                )}
              </PageLink>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}
