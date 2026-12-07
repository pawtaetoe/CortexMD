import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Breadcrumbs } from '../sidebar/Breadcrumbs.jsx'
import { editProperties, errorMessage, folderView } from '../vault/vault.js'
import { FolderKanban } from './FolderKanban.jsx'
import { FolderTable } from './FolderTable.jsx'
import { ViewSwitch } from './ViewSwitch.jsx'
import { columnLabel, statusLabel } from './folderRows.js'

const NO_EDITS = new Map()

// A page shown as its sub-pages' Table or Kanban board (docs/03 §4 item 3), in place of its
// document: the page bar (trail, view strip, ⋯), the page's title, then the view. Pages come
// from the index and reload whenever the notes list does (`version`), keeping the last list
// until the next arrives.
// - `view`: 'table' or 'kanban'; `onView(view)` switches.
// - `onOpen(entry)`, `onCreate(parent)`: open a page, or start one inside this one.
// - `onChanged()`: after a property was written, so the notes list catches up.
// - `onNews(text)`: says what a move did, for screen readers.
export function FolderView({
  path,
  title,
  icon,
  view,
  onView,
  titles,
  version,
  readOnly,
  onOpen,
  onCreate,
  onChanged,
  onNews,
  onPageMenu,
  pageMenuOpen,
}) {
  const [listing, setListing] = useState({ status: 'loading', notes: [], more: false })
  // Each property written meanwhile shows at once: `path` to `{ key: { value, seq } }`.
  const [edits, setEdits] = useState(NO_EDITS)
  const [failure, setFailure] = useState('')
  const loads = useRef(0)
  const writes = useRef(Promise.resolve())
  const seq = useRef(0)

  // The newest load wins.
  const load = useCallback(async () => {
    const mine = ++loads.current
    try {
      const result = await folderView(path)
      if (mine === loads.current) setListing({ status: 'ready', ...result })
    } catch (error) {
      if (mine === loads.current) {
        setListing((current) => ({ ...current, status: 'error', error: errorMessage(error) }))
      }
    }
  }, [path])
  useEffect(() => {
    load()
  }, [load, version])

  const notes = useMemo(() => withEdits(listing.notes, edits), [listing.notes, edits])

  // Writes run one after another, through the same compare-and-swap write as the Calendar's
  // moves; a failure says why above the view and the index's value shows again.
  const edit = (note, key, value) => {
    const mark = ++seq.current
    setEdits((current) => editsWith(current, note.path, key, { value, seq: mark }))
    setFailure('')
    writes.current = writes.current.then(async () => {
      try {
        await editProperties(note.path, [[key, value]])
        onChanged?.()
      } catch (error) {
        // Kept changing elsewhere through every retry: its latest shows below, to try again.
        const why =
          error?.code === 'STALE_REV'
            ? 'It kept changing elsewhere, so its latest is shown. Try again.'
            : errorMessage(error)
        setFailure(`Couldn’t change ${columnLabel(key)} of “${note.title}”. ${why}`)
      }
      await load()
      setEdits((current) => editsWithout(current, note.path, key, mark))
    })
  }
  const move = (note, status) => {
    edit(note, 'status', status || null)
    onNews?.(`Moved ${note.title} to ${statusLabel(status)}`)
  }

  const empty = listing.status === 'ready' && notes.length === 0
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="sticky top-0 z-10 flex h-11 shrink-0 items-center justify-end gap-3 bg-white px-3 dark:bg-stone-950">
        <Breadcrumbs path={path} title={title} titles={titles} onOpen={onOpen} />
        <ViewSwitch view={view} onChange={onView} />
        <button
          type="button"
          aria-label="Page options"
          title="Copy, pin and more"
          aria-haspopup="menu"
          aria-expanded={pageMenuOpen}
          onClick={(event) => onPageMenu(event.currentTarget)}
          className={`${headerButton} ${pageMenuOpen ? 'bg-stone-100 text-stone-800 dark:bg-stone-800 dark:text-stone-100' : ''}`}
        >
          <span aria-hidden="true">⋯</span>
        </button>
      </div>
      <div className="shrink-0 px-6 pt-5 pb-4">
        <h1 className="flex items-center gap-2 text-3xl font-semibold tracking-tight">
          {icon && <span aria-hidden="true">{icon}</span>}
          <span className="min-w-0 truncate">{title}</span>
        </h1>
        <p className="mt-1 text-sm text-stone-500 dark:text-stone-400">
          {listing.status === 'ready' && pageCount(notes.length, listing.more)}
        </p>
      </div>
      {failure && (
        <p
          role="alert"
          className="mx-6 mb-3 shrink-0 rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-sm text-red-900 dark:border-red-900 dark:bg-red-950 dark:text-red-100"
        >
          <span aria-hidden="true">⚠ </span>
          {failure}
        </p>
      )}
      {listing.status === 'error' ? (
        <div
          role="alert"
          className="mx-6 flex shrink-0 items-center gap-3 rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-sm text-red-900 dark:border-red-900 dark:bg-red-950 dark:text-red-100"
        >
          <span className="min-w-0 flex-1">
            Couldn’t list the pages inside “{title}”. {listing.error}
          </span>
          <button type="button" onClick={load} className={headerButton}>
            Retry
          </button>
        </div>
      ) : listing.status === 'loading' ? (
        // Static, the shape of the rows to come.
        <div aria-hidden="true" className="space-y-2 px-6">
          {[0, 1, 2].map((row) => (
            <div key={row} className="h-8 rounded-md bg-stone-100 dark:bg-stone-800" />
          ))}
        </div>
      ) : empty ? (
        <div className="px-6 text-sm text-stone-600 dark:text-stone-300">
          <p>No pages inside “{title}” yet.</p>
          {!readOnly && (
            <button
              type="button"
              onClick={() => onCreate(path)}
              className="mt-2 rounded-md bg-indigo-600 px-3 py-1.5 font-medium text-white transition-colors duration-[120ms] hover:bg-indigo-700 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-400"
            >
              Add a page inside
            </button>
          )}
        </div>
      ) : view === 'kanban' ? (
        <FolderKanban notes={notes} readOnly={readOnly} onOpen={onOpen} onMove={move} />
      ) : (
        <FolderTable notes={notes} readOnly={readOnly} onOpen={onOpen} onEdit={edit} />
      )}
    </div>
  )
}

function pageCount(count, more) {
  const pages = `${count.toLocaleString()} ${count === 1 ? 'page' : 'pages'}`
  return more ? `The first ${pages} by title. Open the rest from the sidebar.` : pages
}

// `notes` with the edits under way applied; a `null` value removes the key.
function withEdits(notes, edits) {
  if (!edits.size) return notes
  return notes.map((note) => {
    const pending = edits.get(note.path)
    if (!pending) return note
    const properties = { ...note.properties }
    for (const [key, { value }] of Object.entries(pending)) {
      if (value === null) delete properties[key]
      else properties[key] = value
    }
    return { ...note, properties }
  })
}

function editsWith(edits, path, key, edit) {
  const next = new Map(edits)
  next.set(path, { ...next.get(path), [key]: edit })
  return next
}

// Drops the edit `seq` of `path`'s `key`, unless a newer one replaced it.
function editsWithout(edits, path, key, seq) {
  if (edits.get(path)?.[key]?.seq !== seq) return edits
  const next = new Map(edits)
  const rest = { ...next.get(path) }
  delete rest[key]
  if (Object.keys(rest).length) next.set(path, rest)
  else next.delete(path)
  return next
}

const headerButton =
  'shrink-0 rounded-md px-2 py-1 text-sm text-stone-500 transition-colors duration-[120ms] hover:bg-stone-100 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-800 dark:hover:text-stone-100'
