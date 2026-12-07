import { useEffect, useRef, useState } from 'react'
import { errorMessage } from '../vault/vault.js'
import { DiffHunks, DiffSkeleton } from './DiffHunks.jsx'
import { trapTab } from '../ui/trapTab.js'

const STALE =
  'The note or your copy changed while this was open, so nothing was changed. Here they are as they are now.'
// Read out before each line, so a side doesn't hang on its colour.
const SIDE_LABELS = { removed: 'Theirs: ', added: 'Yours: ', same: '' }

// The note beside the conflict copy of your edits, to keep one (docs/03 §2, Overlap).
// - `title`: the note's title, for the heading.
// - `compare()`: resolves to `compareNotes` hunks, removed lines theirs and added lines mine.
// - `keep(side)`: keeps 'mine' or 'theirs' and moves the copy to the Bin; rejects with a
//   vault error. The parent closes the dialog.
// - `onClose()`: closes keeping both; focus returns where it was.
// - `focusFallback()`: focuses something else when where focus was has gone.
export function ConflictCompare({ title, compare, keep, onClose, focusFallback }) {
  const [diff, setDiff] = useState({ status: 'loading' })
  const [keeping, setKeeping] = useState({ status: 'idle' })
  const [reloads, setReloads] = useState(0)
  const dialog = useRef(null)
  const changes = useRef(null)
  // Captured before the dialog takes focus.
  const [returnTo] = useState(() => document.activeElement)

  useEffect(() => {
    dialog.current?.focus()
  }, [])

  useEffect(() => {
    let current = true
    compare().then(
      (hunks) => current && setDiff({ status: 'ready', hunks }),
      (error) => current && setDiff({ status: 'error', error: errorMessage(error) }),
    )
    return () => {
      current = false
    }
  }, [compare, reloads])

  // Once the changes show, the keyboard lands on them, so arrows scroll a long diff.
  useEffect(() => {
    if (diff.status === 'ready' && document.activeElement === dialog.current) {
      changes.current?.focus()
    }
  }, [diff])

  const busy = keeping.status === 'mine' || keeping.status === 'theirs'

  // A keep under way finishes first; the dialog then closes by itself.
  const close = () => {
    if (busy) return
    onClose()
    // A save while open can take the banner, and its Compare button, away.
    if (returnTo?.isConnected) returnTo.focus()
    else focusFallback()
  }

  const reload = () => {
    // The focused button may go while loading; focus waits on the dialog.
    dialog.current?.focus()
    setDiff({ status: 'loading' })
    setReloads((count) => count + 1)
  }

  const onKeep = async (side) => {
    if (busy) return
    setKeeping({ status: side })
    try {
      await keep(side)
    } catch (error) {
      // Keys keep reaching the dialog whatever happened to the focused button.
      if (!dialog.current?.contains(document.activeElement)) dialog.current?.focus()
      const stale = error?.code === 'STALE_REV'
      setKeeping({
        status: 'error',
        error: stale ? STALE : `Couldn’t keep that version. ${errorMessage(error)}`,
      })
      if (stale) reload()
    }
  }

  const onKeyDown = (event) => {
    if (event.key === 'Escape') {
      event.preventDefault()
      close()
    } else if (event.key === 'Tab') {
      trapTab(event, dialog.current)
    }
  }

  const ready = diff.status === 'ready'
  const identical = ready && diff.hunks.length === 0

  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex justify-end bg-stone-950/30 dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return
        // Without this, the click's default focus step blurs the element focus returns to.
        event.preventDefault()
        close()
      }}
    >
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby="compare-heading"
        tabIndex={-1}
        onKeyDown={onKeyDown}
        className="sheet-enter flex h-full w-full max-w-3xl flex-col bg-white shadow-2xl shadow-stone-900/20 outline-none dark:bg-stone-900 dark:shadow-black/50"
      >
        <header className="flex items-start gap-4 border-b border-stone-200 px-6 py-4 dark:border-stone-700">
          <div className="min-w-0 flex-1">
            <h2 id="compare-heading" className="text-base font-semibold">
              Compare versions
            </h2>
            <p className="truncate text-sm text-stone-500 dark:text-stone-400">{title}</p>
          </div>
          <button
            type="button"
            onClick={close}
            aria-label="Close compare"
            aria-disabled={busy || undefined}
            className="rounded-md px-2 py-1 text-lg leading-none text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 aria-disabled:cursor-wait dark:text-stone-400 dark:hover:bg-stone-800"
          >
            <span aria-hidden="true">×</span>
          </button>
        </header>
        <section
          ref={changes}
          aria-label="Changes"
          aria-busy={!ready && diff.status !== 'error'}
          // A Tab stop, so long diffs scroll with the arrow and Page keys.
          tabIndex={ready ? 0 : -1}
          className="min-h-0 flex-1 overflow-y-auto px-6 py-4 outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-indigo-300 dark:focus-visible:ring-indigo-700"
        >
          <Changes diff={diff} onRetry={reload} />
        </section>
        <footer className="flex items-center gap-3 border-t border-stone-200 px-6 py-3 dark:border-stone-700">
          <p
            role={keeping.status === 'error' ? 'alert' : 'status'}
            className={`min-w-0 flex-1 text-sm ${
              keeping.status === 'error'
                ? 'text-red-700 dark:text-red-300'
                : 'text-stone-500 dark:text-stone-400'
            }`}
          >
            {keeping.status === 'error'
              ? keeping.error
              : 'Either way the copy goes to the Bin, where you can restore it.'}
          </p>
          <button
            type="button"
            onClick={() => onKeep('theirs')}
            disabled={!ready}
            // Not `disabled` while busy: that would drop the focus it holds out of the dialog.
            aria-disabled={busy || undefined}
            className="shrink-0 rounded-lg border border-stone-300 px-3 py-1.5 text-sm font-medium text-stone-800 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400 disabled:cursor-not-allowed disabled:text-stone-400 aria-disabled:cursor-wait aria-disabled:opacity-80 dark:border-stone-600 dark:text-stone-100 dark:hover:bg-stone-800 dark:disabled:text-stone-500"
          >
            {keeping.status === 'theirs' ? 'Keeping…' : 'Keep theirs'}
          </button>
          <button
            type="button"
            onClick={() => onKeep('mine')}
            disabled={!ready || identical}
            aria-disabled={busy || undefined}
            className="shrink-0 rounded-lg bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white transition-colors duration-[120ms] hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400 disabled:cursor-not-allowed disabled:bg-stone-300 disabled:text-stone-600 aria-disabled:cursor-wait aria-disabled:opacity-80 dark:disabled:bg-stone-700 dark:disabled:text-stone-300"
          >
            {keeping.status === 'mine' ? 'Keeping…' : 'Keep mine'}
          </button>
        </footer>
      </div>
    </div>
  )
}

function Changes({ diff, onRetry }) {
  if (diff.status === 'loading') return <DiffSkeleton />
  if (diff.status === 'error') {
    return (
      <div role="alert" className="text-sm">
        <p>Couldn’t compare the note with your copy. {diff.error}</p>
        <button
          type="button"
          onClick={onRetry}
          className="mt-2 rounded-md px-2 py-1 font-medium transition-colors duration-[120ms] hover:bg-stone-100 dark:hover:bg-stone-800"
        >
          Retry
        </button>
      </div>
    )
  }
  if (diff.hunks.length === 0) {
    return (
      <p className="text-sm text-stone-500 dark:text-stone-400">
        Your copy matches the note as it is now. Keep theirs to clear the copy away.
      </p>
    )
  }
  return (
    <div>
      <p className="mb-3 text-sm text-stone-500 dark:text-stone-400">
        Lines marked − (red) are theirs, in the note as it is now. Lines marked + (green) are yours,
        in the copy.
      </p>
      <DiffHunks hunks={diff.hunks} labels={SIDE_LABELS} />
    </div>
  )
}
