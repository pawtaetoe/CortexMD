import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { smallButton } from '../../panels/settingsControls.js'
import { errorMessage } from '../../vault/vault.js'

// One area of the Repository admin tab: a heading that folds it, and its controls, mounted
// the first time it scrolls into sight or is unfolded, so it loads only then. Once loaded it
// stays mounted while folded, so unfolding shows it at once.
export function AdminSection({ title, description, children }) {
  const [open, setOpen] = useState(true)
  // Without an observer (tests, old webviews), it loads at once.
  const [seen, setSeen] = useState(() => typeof IntersectionObserver === 'undefined')
  const box = useRef(null)
  const id = useId()

  useEffect(() => {
    if (seen) return undefined
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) setSeen(true)
    })
    observer.observe(box.current)
    return () => observer.disconnect()
  }, [seen])

  return (
    <section ref={box} aria-labelledby={`${id}-heading`} className="space-y-3">
      <div>
        <h2
          id={`${id}-heading`}
          className="text-base font-semibold text-stone-900 dark:text-stone-100"
        >
          <button
            type="button"
            aria-expanded={open}
            aria-controls={`${id}-body`}
            onClick={() => {
              setOpen(!open)
              setSeen(true)
            }}
            className="-ml-1 flex items-center gap-1.5 rounded-md px-1 text-left focus-visible:outline-2 focus-visible:outline-indigo-400"
          >
            <span
              aria-hidden="true"
              className={`inline-block text-xs text-stone-400 ${open ? 'rotate-90' : ''}`}
            >
              ▶
            </span>
            {title}
          </button>
        </h2>
        <p className="mt-1 text-sm text-stone-500 dark:text-stone-400">{description}</p>
      </div>
      <div id={`${id}-body`} hidden={!open} className="min-w-0 space-y-3">
        {seen ? children : <Skeleton />}
      </div>
    </section>
  )
}

// Reads `fetcher()` for `key` (a string naming what it reads) once mounted and whenever
// `key` changes, the newest read winning.
// - `ready`: `{ data }` or `{ error }` for this key; null while the first read runs.
// - `reload()`: reads again, keeping what shows until the answer comes.
// - `retry()`: reads again after an error, showing the skeleton meanwhile.
// - `setData(change)`: updates what shows, as after a write GitHub answered.
export function useAdminData(key, fetcher) {
  const [result, setResult] = useState(null)
  const latest = useRef(fetcher)
  const keyNow = useRef(key)
  useEffect(() => {
    latest.current = fetcher
    keyNow.current = key
  })
  const reload = useCallback(
    () =>
      latest.current().then(
        (data) => keyNow.current === key && setResult({ key, data }),
        (error) => keyNow.current === key && setResult({ key, error: errorMessage(error) }),
      ),
    [key],
  )
  useEffect(() => {
    reload()
  }, [reload])
  const retry = () => {
    setResult(null)
    reload()
  }
  const setData = (change) =>
    setResult((current) =>
      current?.data === undefined ? current : { ...current, data: change(current.data) },
    )
  return { ready: result?.key === key ? result : null, reload, retry, setData }
}

// One change at a time, with a line saying what it did or why it failed.
// - `run(action, done)`: resolves true once `action()` did; `done` is the line then.
// - `busy`: a change is running, so controls hold off; `say(text)`: the line, as from a sheet.
export function useAdminAction() {
  const [busy, setBusy] = useState(false)
  // `{ kind: 'done' | 'error', text }` after a change.
  const [note, setNote] = useState(null)
  const run = async (action, done) => {
    if (busy) return false
    setBusy(true)
    setNote(null)
    try {
      await action()
      if (done) setNote({ kind: 'done', text: done })
      return true
    } catch (error) {
      setNote({ kind: 'error', text: errorMessage(error) })
      return false
    } finally {
      setBusy(false)
    }
  }
  return { busy, note, run, say: (text) => setNote({ kind: 'done', text }) }
}

// The line under a section's controls; always there, so a note never shifts the page.
export function ActionNote({ note }) {
  return (
    <p
      aria-live="polite"
      className={`min-h-4 text-xs ${note?.kind === 'error' ? 'text-red-700 dark:text-red-300' : 'text-stone-500 dark:text-stone-400'}`}
    >
      {note?.text}
    </p>
  )
}

// What a read shows: a skeleton while it runs, the error with Retry, else `children(data)`.
// `what` names it in the error, as "the collaborators".
export function Loaded({ ready, retry, what, rows, children }) {
  if (ready?.error) {
    return (
      <div role="alert" className="flex items-center gap-3 text-sm">
        <span aria-hidden="true">⚠</span>
        <span className="min-w-0 flex-1">
          Couldn’t read {what}. {ready.error}
        </span>
        <button type="button" onClick={retry} className={smallButton}>
          Retry
        </button>
      </div>
    )
  }
  if (!ready) return <Skeleton rows={rows} />
  return children(ready.data)
}

// Static rows the shape of those to come (no pulse).
export function Skeleton({ rows = 3 }) {
  return (
    <div aria-hidden="true" data-testid="admin-skeleton" className="space-y-2">
      {Array.from({ length: rows }, (_, row) => (
        <div key={row} className="h-8 rounded-md bg-stone-100 dark:bg-stone-800" />
      ))}
    </div>
  )
}

export function Empty({ children }) {
  return <p className="text-sm text-stone-500 dark:text-stone-400">{children}</p>
}

// A list of rows with hairlines between them.
export const rowList =
  'divide-y divide-stone-100 rounded-lg border border-stone-200 dark:divide-stone-800 dark:border-stone-700'
export const row = 'flex min-w-0 flex-wrap items-center gap-2 px-3 py-2 text-sm'
export const muted = 'text-xs text-stone-500 dark:text-stone-400'
export const caption = 'block text-xs text-stone-600 dark:text-stone-300'

const WHEN = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' })

// An ISO time as the locale writes it; '' when missing or unreadable.
export function formatWhen(iso) {
  const date = new Date(iso ?? '')
  return Number.isNaN(date.getTime()) ? '' : WHEN.format(date)
}
