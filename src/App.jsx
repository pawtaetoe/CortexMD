import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { CommandPalette } from './components/CommandPalette.jsx'
import { NoteEditor } from './components/NoteEditor.jsx'
import { Sidebar } from './components/Sidebar.jsx'
import {
  HISTORY_COMMAND,
  NEW_PAGE_COMMAND,
  PALETTE_SHORTCUT,
  isPaletteShortcut,
} from './palette.js'
import { createNote, createSubPage, errorMessage, listNotes, readNote } from './vault.js'
import { noteSource, showView } from './viewTransition.js'

// Sidebar plus the open note; the previous note stays until the next one has loaded.
export function App() {
  const [notes, setNotes] = useState({ status: 'loading', items: [] })
  const [open, setOpen] = useState(null)
  const [openError, setOpenError] = useState(null)
  const [historyOpen, setHistoryOpen] = useState(false)

  const loadNotes = useCallback(async () => {
    try {
      setNotes({ status: 'ready', items: await listNotes() })
    } catch (error) {
      setNotes((current) => ({ ...current, status: 'error', error: errorMessage(error) }))
    }
  }, [])

  useEffect(() => {
    loadNotes()
  }, [loadNotes])

  const openPath = useRef(null)
  // `focus` ('title' | 'body') puts the cursor in the note once it shows.
  // Resolves to whether the note is open.
  const openNote = useCallback(async (entry, focus) => {
    // Reopening the open note would start a second saver over a stale base.
    if (entry.path === openPath.current) return true
    try {
      const note = await readNote(entry.path)
      openPath.current = entry.path
      showView(() => {
        setOpenError(null)
        setOpen({ path: entry.path, title: entry.title, note, focus })
        setHistoryOpen(false)
      }, noteSource(entry.path))
      return true
    } catch (error) {
      setOpenError({ entry, message: errorMessage(error) })
      return false
    }
  }, [])

  // Ctrl/⌘+K opens the palette from anywhere; inside it, the same keys close it.
  const [paletteOpen, setPaletteOpen] = useState(false)
  useEffect(() => {
    const onKeyDown = (event) => {
      if (isPaletteShortcut(event)) {
        event.preventDefault()
        setPaletteOpen(true)
      }
    }
    window.addEventListener('keydown', onKeyDown, true)
    return () => window.removeEventListener('keydown', onKeyDown, true)
  }, [])
  const noteIsOpen = open !== null
  const titles = useMemo(
    () => new Map(notes.items.map((item) => [item.path, item.title])),
    [notes.items],
  )
  const icons = useMemo(
    () => new Map(notes.items.filter((item) => item.icon).map((item) => [item.path, item.icon])),
    [notes.items],
  )
  const commands = useMemo(
    () => [...(noteIsOpen ? [HISTORY_COMMAND] : []), NEW_PAGE_COMMAND],
    [noteIsOpen],
  )

  // A new page at the top of the vault, or inside `parentPath`.
  const createAndOpen = useCallback(
    async (parentPath) => {
      try {
        const entry = parentPath ? await createSubPage(parentPath, '') : await createNote()
        await loadNotes()
        // A new page starts with naming it.
        return await openNote(entry, 'title')
      } catch (error) {
        setOpenError({ entry: null, message: errorMessage(error) })
        return false
      }
    },
    [loadNotes, openNote],
  )

  // Focus moves into the opened note; if nothing opens, it goes back to `returnTo`.
  const runPaletteAction = async (action, returnTo) => {
    if (action.kind === 'history') {
      // The panel returns focus to whatever was focused when it opened.
      returnTo?.focus?.()
      setHistoryOpen(true)
      return
    }
    const alreadyOpen = action.kind === 'open' && action.path === openPath.current
    const opened =
      !alreadyOpen &&
      (action.kind === 'open'
        ? await openNote({ path: action.path, title: action.title }, 'body')
        : await createAndOpen())
    if (!opened) returnTo?.focus?.()
  }

  return (
    <div className="grid h-full grid-cols-[16rem_minmax(0,1fr)] bg-stone-50 text-stone-800 dark:bg-stone-900 dark:text-stone-200">
      <Sidebar
        notes={notes}
        activePath={open?.path ?? null}
        onOpen={openNote}
        onCreate={createAndOpen}
        onRetry={loadNotes}
      />
      {/* A stable gutter: the page never shifts sideways when a scrollbar appears. */}
      <main className="min-w-0 overflow-y-auto bg-white [scrollbar-gutter:stable] dark:bg-stone-950">
        {openError && (
          <div
            role="alert"
            className="mx-auto mt-6 flex max-w-[45rem] items-center gap-3 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-900 dark:border-red-900 dark:bg-red-950 dark:text-red-100"
          >
            <span aria-hidden="true">⚠</span>
            <span className="min-w-0 flex-1">{openError.message}</span>
            {openError.entry && (
              <button
                type="button"
                className="rounded-md px-2 py-1 font-medium transition-colors duration-[120ms] hover:bg-red-100 dark:hover:bg-red-900"
                onClick={() => openNote(openError.entry)}
              >
                Retry
              </button>
            )}
          </div>
        )}
        {open ? (
          <div key={open.path} className="view-enter note-view">
            <NoteEditor
              path={open.path}
              title={open.title}
              initialNote={open.note}
              focus={open.focus}
              historyOpen={historyOpen}
              onHistoryOpenChange={setHistoryOpen}
              onOpen={openNote}
              onTitleSaved={loadNotes}
              onNoteCreated={loadNotes}
              titles={titles}
              icons={icons}
            />
          </div>
        ) : (
          <div className="view-enter note-view flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
            <p className="text-lg font-medium">Pick a note to start writing</p>
            <p className="text-sm text-stone-500 dark:text-stone-400">
              Choose one from the sidebar, use New page to start one, or press{' '}
              <kbd className="rounded border border-stone-300 px-1 font-sans text-xs dark:border-stone-600">
                {PALETTE_SHORTCUT}
              </kbd>{' '}
              to search.
            </p>
          </div>
        )}
      </main>
      {paletteOpen && (
        <CommandPalette
          commands={commands}
          onRun={runPaletteAction}
          onClose={() => setPaletteOpen(false)}
        />
      )}
    </div>
  )
}
