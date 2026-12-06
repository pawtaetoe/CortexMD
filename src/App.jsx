import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { CommandPalette } from './components/CommandPalette.jsx'
import { NoteEditor } from './components/NoteEditor.jsx'
import { NotePicker } from './components/NotePicker.jsx'
import { Sidebar } from './components/Sidebar.jsx'
import { noteToReopen, rememberNote } from './lastNote.js'
import { canMoveTo, movedPath, relocatePage } from './pageMoves.js'
import {
  HISTORY_COMMAND,
  MOVE_PAGE_COMMAND,
  NEW_PAGE_COMMAND,
  PALETTE_SHORTCUT,
  isPaletteShortcut,
} from './palette.js'
import {
  createNote,
  createSubPage,
  errorMessage,
  listNotes,
  movePage,
  onVaultChanged,
  readNote,
} from './vault.js'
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

  // The next launch reopens the note open now; nothing is open yet before the launch reopen.
  const launched = useRef(false)
  const openedPath = open?.path ?? null
  useEffect(() => {
    if (openedPath || launched.current) rememberNote(openedPath)
  }, [openedPath])

  // On launch, once the list is in, the last note opens; a note opened first wins.
  useEffect(() => {
    if (launched.current || notes.status !== 'ready') return
    launched.current = true
    const last = noteToReopen(notes.items)
    if (last && openPath.current === null) openNote(last)
  }, [notes, openNote])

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
    () => [...(noteIsOpen ? [HISTORY_COMMAND, MOVE_PAGE_COMMAND] : []), NEW_PAGE_COMMAND],
    [noteIsOpen],
  )

  // The open note's saver, so a move can hold its saves.
  const saverRef = useRef(null)

  // Notes another app changed: the sidebar catches up, and the open note shows the new text
  // unless edits here are waiting, which then merge on their save (docs/03 §2).
  useEffect(() => {
    // The open note's saver, if it is still `path`'s: a note opening meanwhile has its own.
    const saverOf = (path) => {
      const handle = saverRef.current
      return openPath.current === path && handle?.path() === path ? handle.saver : null
    }
    const changed = async (paths) => {
      loadNotes()
      const current = openPath.current
      if (!current || !paths.includes(current)) return
      try {
        const saver = saverOf(current)
        if (!saver) return
        // A save or write running now may fail and leave the change unseen: look again after.
        const running = saver.running
        saverOf(current)?.adoptExternal(await readNote(current))
        if (!running) return
        await running
        if (saverOf(current) === saver) saver.adoptExternal(await readNote(current))
      } catch {
        // Deleted or unreadable: the next save says so, with the edits kept in a copy.
      }
    }
    const listening = onVaultChanged(changed)
    return () => {
      listening.then((stop) => stop())
    }
  }, [loadNotes])
  // Read out after a move, as the moved row leaves its place.
  const [moveNews, setMoveNews] = useState('')
  // Moves `page` inside `parent` (null: the top level); resolves to whether it moved.
  const movePageTo = useCallback(
    async (page, parent) => {
      const current = openPath.current
      const handle = saverRef.current
      const saver = handle?.saver
      let moves
      try {
        const open = current && handle ? { path: current, ...handle } : null
        moves = await relocatePage(page, parent, open, { readNote, movePage })
      } catch (error) {
        setOpenError({ entry: null, message: errorMessage(error) })
        return false
      }
      if (!moves.length) return true
      const now = current && movedPath(current, moves)
      // Opening another note meanwhile wins; its view is left alone.
      const stillOpen = () => openPath.current === current || openPath.current === now
      if (now !== current && stillOpen()) openPath.current = now
      const title = (path) => notes.items.find((item) => item.path === path)?.title
      setMoveNews(
        `Moved ${title(page) ?? 'the page'} ${parent ? `inside ${title(parent)}` : 'to the top level'}`,
      )
      await loadNotes()
      if (current === null || !stillOpen()) return true
      try {
        if (now !== current) {
          // The open page moved: what was typed during the move is saved at the new path
          // first, so the editor reopens there with it.
          await saver?.flush()
          const note = await readNote(now)
          if (openPath.current !== now) return true
          const active = document.activeElement
          const focus = active?.classList.contains('note-title')
            ? 'title'
            : active?.closest('.note-content')
              ? 'body'
              : undefined
          setOpen((shown) => shown && { ...shown, path: now, note, focus })
        } else if (saver && !saver.hasUnsaved) {
          // Its links to the moved pages may have been rewritten on disk.
          const fresh = await readNote(current)
          const unchanged = openPath.current === current && !saver.hasUnsaved
          if (unchanged && fresh.rev !== saver.base.rev) saver.replaceWith(fresh)
        }
      } catch (error) {
        setOpenError({ entry: null, message: errorMessage(error) })
      }
      return true
    },
    [loadNotes, notes.items],
  )
  // "Move page to…" for the open page: `{ page, anchor, returnTo }` while picking.
  const [moving, setMoving] = useState(null)
  const closeMoving = useCallback(() => {
    moving?.returnTo?.focus?.()
    setMoving(null)
  }, [moving])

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
    if (action.kind === 'move') {
      const title = document.querySelector('.note-title')
      setMoving({
        page: openPath.current,
        anchor: title?.getBoundingClientRect() ?? { left: 0, top: 0, bottom: 0 },
        returnTo: title ?? returnTo,
      })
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
        onMove={movePageTo}
        onRetry={loadNotes}
      />
      <p role="status" className="sr-only">
        {moveNews}
      </p>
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
              saverRef={saverRef}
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
      {moving && (
        <NotePicker
          anchor={moving.anchor}
          exclude={moving.page}
          allows={(path) => canMoveTo(moving.page, path)}
          topLevel={canMoveTo(moving.page, null)}
          onPick={(target) => {
            closeMoving()
            movePageTo(moving.page, target.path)
          }}
          onClose={closeMoving}
        />
      )}
    </div>
  )
}
