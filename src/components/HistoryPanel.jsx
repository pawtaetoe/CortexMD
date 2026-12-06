import { useEffect, useRef, useState } from 'react'
import { ACTOR_LABELS, formatWhen, noteVersions } from '../history.js'
import { errorMessage } from '../vault.js'

const LISTBOX_ID = 'history-versions'
const DIFF_MARKS = { removed: '−', added: '+', same: ' ' }
const DIFF_LABELS = { removed: 'Removed: ', added: 'Added: ', same: '' }
const DIFF_STYLES = {
  removed: 'bg-red-50 text-red-900 dark:bg-red-950/60 dark:text-red-100',
  added: 'bg-emerald-50 text-emerald-900 dark:bg-emerald-950/60 dark:text-emerald-100',
  same: 'text-stone-500 dark:text-stone-400',
}

const FOCUSABLE = 'button:not([disabled]), [tabindex="0"]'

function versionTitle(version) {
  return version.savedAt === null
    ? `Before ${formatWhen(version.replacedAt)}`
    : formatWhen(version.savedAt)
}

function versionDetail(version) {
  return version.author === null ? 'Earliest kept version' : ACTOR_LABELS[version.author]
}

// A note's earlier versions with a diff against the note now and Restore (docs/03 §4 item 5).
// - `title`: the note's title, for the heading.
// - `loadHistory()`: resolves to what `noteHistory` returns, after saving pending edits.
// - `compare(hash)`: resolves to `compareVersion` hunks.
// - `restore(version)`: restores it; rejects with a vault error. The parent closes the panel.
// - `onClose()`: closes without restoring; focus returns where it was.
// - `changes`: counts changes another app made to the note; each loads the history again.
export function HistoryPanel({ title, loadHistory, compare, restore, onClose, changes = 0 }) {
  const [list, setList] = useState({ status: 'loading' })
  const [selected, setSelected] = useState(0)
  const [diffs, setDiffs] = useState({})
  const [restoring, setRestoring] = useState({ status: 'idle' })
  const [reloads, setReloads] = useState(0)
  const dialog = useRef(null)
  const listbox = useRef(null)
  // Versions whose diff was asked for since the last reload; answers from before a reload
  // are dropped.
  const requested = useRef(new Set())
  const alive = useRef(false)
  // Captured before the panel takes focus.
  const [returnTo] = useState(() => document.activeElement)

  const versions = list.status === 'ready' ? list.versions : []
  const version = versions[selected]
  const hash = version?.hash
  const diff = hash ? diffs[hash] : undefined

  useEffect(() => {
    alive.current = true
    dialog.current?.focus()
    return () => {
      alive.current = false
    }
  }, [])

  // The `changes` the list shows; after another app's change, the old list stays up until
  // the new one is in, and diffs against the old text are dropped then.
  const shownChanges = useRef(changes)
  useEffect(() => {
    let current = true
    loadHistory().then(
      (history) => {
        if (!current) return
        // A focused Retry or Restore button may go; as in `reload`, focus waits on the dialog.
        const active = document.activeElement
        if (active !== listbox.current && dialog.current?.contains(active)) dialog.current.focus()
        if (shownChanges.current !== changes) {
          shownChanges.current = changes
          requested.current = new Set()
          setDiffs({})
          setSelected(0)
        }
        setList({ status: 'ready', ...noteVersions(history) })
      },
      (error) => {
        if (current) setList({ status: 'error', error: errorMessage(error) })
      },
    )
    return () => {
      current = false
    }
  }, [loadHistory, reloads, changes])

  // Once versions show, the keyboard lands on the list unless it moved on already.
  useEffect(() => {
    if (list.status === 'ready' && document.activeElement === dialog.current) {
      listbox.current?.focus()
    }
  }, [list])

  // A diff with no entry yet is loading.
  useEffect(() => {
    if (!hash || requested.current.has(hash)) return
    const asked = requested.current
    asked.add(hash)
    const settle = (result) => {
      if (alive.current && requested.current === asked) {
        setDiffs((known) => ({ ...known, [hash]: result }))
      }
    }
    compare(hash).then(
      (hunks) => settle({ status: 'ready', hunks }),
      (error) => settle({ status: 'error', error: errorMessage(error) }),
    )
  }, [hash, compare, reloads, list])

  useEffect(() => {
    listbox.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
  }, [selected, list.status])

  const close = () => {
    onClose()
    returnTo?.focus?.()
  }

  // Shows the latest history after the note changed under the panel.
  const reload = () => {
    // The focused Retry or Restore button is about to go; focus waits on the dialog and
    // moves to the list once it loads, so it never leaves the panel.
    dialog.current?.focus()
    requested.current = new Set()
    setDiffs({})
    setSelected(0)
    setList({ status: 'loading' })
    setReloads((count) => count + 1)
  }

  const onRestore = async () => {
    if (restoring.status === 'restoring') return
    setRestoring({ status: 'restoring' })
    try {
      await restore(version)
    } catch (error) {
      // Keys keep reaching the panel whatever happened to the focused button.
      if (!dialog.current?.contains(document.activeElement)) dialog.current?.focus()
      const stale = error?.code === 'STALE_REV'
      setRestoring({
        status: 'error',
        error: stale
          ? 'The note changed while this was open, so nothing was restored. Here is its latest history.'
          : `Couldn’t restore. ${errorMessage(error)}`,
      })
      if (stale) reload()
    }
  }

  const busy = restoring.status === 'restoring'

  const onDialogKeyDown = (event) => {
    if (event.key === 'Escape') {
      event.preventDefault()
      // A restore under way finishes first; the panel then closes by itself.
      if (!busy) close()
    } else if (event.key === 'Tab') {
      // Keeps the keyboard inside the panel.
      const stops = [...dialog.current.querySelectorAll(FOCUSABLE)]
      if (!stops.length) return
      const at = stops.indexOf(document.activeElement)
      const next = event.shiftKey
        ? at <= 0
          ? stops.length - 1
          : at - 1
        : at === stops.length - 1
          ? 0
          : at + 1
      event.preventDefault()
      stops[next].focus()
    }
  }

  const onListKeyDown = (event) => {
    if (!versions.length) return
    const last = versions.length - 1
    const next = {
      ArrowDown: Math.min(selected + 1, last),
      ArrowUp: Math.max(selected - 1, 0),
      Home: 0,
      End: last,
    }[event.key]
    if (next === undefined) return
    event.preventDefault()
    setSelected(next)
    setRestoring({ status: 'idle' })
  }

  const identical = diff?.status === 'ready' && diff.hunks.length === 0

  return (
    <div
      className="fade-enter fixed inset-0 z-40 flex justify-end bg-stone-950/30 dark:bg-black/50"
      onMouseDown={(event) => {
        if (event.target !== event.currentTarget) return
        // Without this, the click's default focus step blurs the element focus returns to.
        event.preventDefault()
        if (!busy) close()
      }}
    >
      <div
        ref={dialog}
        role="dialog"
        aria-modal="true"
        aria-labelledby="history-heading"
        tabIndex={-1}
        onKeyDown={onDialogKeyDown}
        className="sheet-enter flex h-full w-full max-w-4xl flex-col bg-white shadow-2xl shadow-stone-900/20 outline-none dark:bg-stone-900 dark:shadow-black/50"
      >
        <header className="flex items-start gap-4 border-b border-stone-200 px-6 py-4 dark:border-stone-700">
          <div className="min-w-0 flex-1">
            <h2 id="history-heading" className="text-base font-semibold">
              Page history
            </h2>
            <p className="truncate text-sm text-stone-500 dark:text-stone-400">{title}</p>
          </div>
          <button
            type="button"
            onClick={close}
            aria-label="Close history"
            className="rounded-md px-2 py-1 text-lg leading-none text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-800"
          >
            <span aria-hidden="true">×</span>
          </button>
        </header>
        <div className="grid min-h-0 flex-1 grid-cols-[16rem_minmax(0,1fr)]">
          <VersionList
            list={list}
            selected={selected}
            listboxRef={listbox}
            onSelect={(index) => {
              setSelected(index)
              setRestoring({ status: 'idle' })
            }}
            onKeyDown={onListKeyDown}
            onRetry={reload}
          />
          <section
            aria-label="Changes"
            aria-busy={Boolean(version) && !diff}
            // A Tab stop, so long diffs scroll with the arrow and Page keys.
            tabIndex={version ? 0 : -1}
            className="min-h-0 overflow-y-auto px-6 py-4 outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-indigo-300 dark:focus-visible:ring-indigo-700"
          >
            {version && <DiffView diff={diff} onRetry={reload} />}
          </section>
        </div>
        <footer className="flex items-center gap-4 border-t border-stone-200 px-6 py-3 dark:border-stone-700">
          <p
            role={restoring.status === 'error' ? 'alert' : 'status'}
            className={`min-w-0 flex-1 text-sm ${
              restoring.status === 'error'
                ? 'text-red-700 dark:text-red-300'
                : 'text-stone-500 dark:text-stone-400'
            }`}
          >
            {restoring.status === 'error'
              ? restoring.error
              : !version
                ? ''
                : list.deleted
                  ? `${deletedText(list)} Restoring a version brings it back.`
                  : 'Restoring keeps the current text as a version too.'}
          </p>
          <button
            type="button"
            onClick={onRestore}
            disabled={!version || identical || diff?.status !== 'ready'}
            // Not `disabled` while busy: that would drop the focus it holds out of the panel.
            aria-disabled={busy || undefined}
            className="shrink-0 rounded-lg bg-indigo-600 px-3 py-1.5 text-sm font-medium text-white transition-colors duration-[120ms] hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400 disabled:cursor-not-allowed disabled:bg-stone-300 disabled:text-stone-600 aria-disabled:cursor-wait aria-disabled:opacity-80 dark:disabled:bg-stone-700 dark:disabled:text-stone-300"
          >
            {busy ? 'Restoring…' : 'Restore this version'}
          </button>
        </footer>
      </div>
    </div>
  )
}

const deletedText = (list) =>
  list.deletedBy === 'outside' ? 'Another app deleted this note.' : 'This note was deleted.'

function VersionList({ list, selected, listboxRef, onSelect, onKeyDown, onRetry }) {
  if (list.status === 'loading') {
    return (
      <div
        aria-busy="true"
        aria-label="Loading versions"
        className="space-y-2 border-r border-stone-200 p-4 dark:border-stone-700"
      >
        {[0, 1, 2].map((row) => (
          <div
            key={row}
            className="h-10 animate-pulse rounded-lg bg-stone-100 motion-reduce:animate-none dark:bg-stone-800"
          />
        ))}
      </div>
    )
  }
  if (list.status === 'error') {
    return (
      <div role="alert" className="border-r border-stone-200 p-4 text-sm dark:border-stone-700">
        <p>Couldn’t load the history. {list.error}</p>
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
  return (
    <div className="flex min-h-0 flex-col border-r border-stone-200 dark:border-stone-700">
      {list.current && (
        <p className="border-b border-stone-200 px-4 py-3 text-xs text-stone-500 dark:border-stone-700 dark:text-stone-400">
          <span className="block font-medium text-stone-700 dark:text-stone-200">
            Current version
          </span>
          {formatWhen(list.current.savedAt)} · {ACTOR_LABELS[list.current.author]}
        </p>
      )}
      {list.deleted && (
        <p className="border-b border-stone-200 px-4 py-3 text-xs font-medium text-amber-800 dark:border-stone-700 dark:text-amber-200">
          {deletedText(list)}
        </p>
      )}
      {list.versions.length === 0 ? (
        <p className="p-4 text-sm text-stone-500 dark:text-stone-400">
          No earlier versions yet. Each save keeps the version it replaces for 30 days.
        </p>
      ) : (
        <div
          ref={listboxRef}
          id={LISTBOX_ID}
          role="listbox"
          tabIndex={0}
          aria-label="Earlier versions"
          aria-activedescendant={`${LISTBOX_ID}-${selected}`}
          onKeyDown={onKeyDown}
          className="min-h-0 flex-1 overflow-y-auto p-2 outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-indigo-300 dark:focus-visible:ring-indigo-700"
        >
          {list.versions.map((version, index) => {
            const active = index === selected
            return (
              <div
                key={`${index}:${version.hash}`}
                id={`${LISTBOX_ID}-${index}`}
                role="option"
                aria-selected={active}
                onClick={() => onSelect(index)}
                onMouseDown={(event) => {
                  // Keep focus on the list, so arrows keep working after a click.
                  event.preventDefault()
                  listboxRef.current?.focus()
                }}
                className={`cursor-pointer rounded-lg border-l-2 px-3 py-2 transition-colors duration-[120ms] ${
                  active
                    ? 'border-indigo-500 bg-stone-200/70 dark:border-indigo-400 dark:bg-stone-700/70'
                    : 'border-transparent hover:bg-stone-100 dark:hover:bg-stone-800'
                }`}
              >
                <span className="block text-sm font-medium text-stone-800 dark:text-stone-100">
                  {versionTitle(version)}
                </span>
                <span className="block text-xs text-stone-500 dark:text-stone-400">
                  {versionDetail(version)}
                </span>
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}

function DiffView({ diff, onRetry }) {
  if (!diff || diff.status === 'loading') {
    return (
      <div className="space-y-2" aria-hidden="true">
        {[70, 90, 55, 80].map((width) => (
          <div
            key={width}
            style={{ width: `${width}%` }}
            className="h-4 animate-pulse rounded bg-stone-100 motion-reduce:animate-none dark:bg-stone-800"
          />
        ))}
      </div>
    )
  }
  if (diff.status === 'error') {
    return (
      <div role="alert" className="text-sm">
        <p>Couldn’t show this version. {diff.error}</p>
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
        This version matches the note as it is now.
      </p>
    )
  }
  return (
    <div>
      <p className="mb-3 text-sm text-stone-500 dark:text-stone-400">
        Restoring brings back the green lines and removes the red ones.
      </p>
      <div className="space-y-3 font-mono text-[0.8125rem] leading-6">
        {diff.hunks.map((hunk, hunkIndex) => (
          <div
            key={hunkIndex}
            className="overflow-hidden rounded-lg border border-stone-200 dark:border-stone-700"
          >
            {hunk.map((line, lineIndex) => (
              <div key={lineIndex} className={`flex gap-2 px-3 ${DIFF_STYLES[line.kind]}`}>
                <span aria-hidden="true" className="w-3 shrink-0 select-none">
                  {DIFF_MARKS[line.kind]}
                </span>
                <span className="min-w-0 whitespace-pre-wrap break-words">
                  <span className="sr-only">{DIFF_LABELS[line.kind]}</span>
                  {line.text || ' '}
                </span>
              </div>
            ))}
          </div>
        ))}
      </div>
    </div>
  )
}
