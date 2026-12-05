import { useCallback, useEffect, useRef, useState } from 'react'
import { NoteEditor } from './components/NoteEditor.jsx'
import { Sidebar } from './components/Sidebar.jsx'
import { createNote, errorMessage, listNotes, noteFolders, readNote } from './vault.js'

// Sidebar plus the open note; the previous note stays until the next one has loaded.
export function App() {
  const [folders, setFolders] = useState([])
  const [notes, setNotes] = useState({ status: 'loading', items: [] })
  const [open, setOpen] = useState(null)
  const [openError, setOpenError] = useState(null)

  const loadNotes = useCallback(async () => {
    try {
      const [folderList, items] = await Promise.all([noteFolders(), listNotes()])
      setFolders(folderList)
      setNotes({ status: 'ready', items })
    } catch (error) {
      setNotes((current) => ({ ...current, status: 'error', error: errorMessage(error) }))
    }
  }, [])

  useEffect(() => {
    loadNotes()
  }, [loadNotes])

  const openPath = useRef(null)
  const openNote = useCallback(async (entry) => {
    // Reopening the open note would start a second saver over a stale base.
    if (entry.path === openPath.current) return
    try {
      const note = await readNote(entry.path)
      setOpenError(null)
      openPath.current = entry.path
      setOpen({ ...entry, note })
    } catch (error) {
      setOpenError({ entry, message: errorMessage(error) })
    }
  }, [])

  const createAndOpen = useCallback(
    async (noteType) => {
      try {
        const entry = await createNote(noteType)
        await loadNotes()
        await openNote(entry)
      } catch (error) {
        setOpenError({ entry: null, message: errorMessage(error) })
      }
    },
    [loadNotes, openNote],
  )

  return (
    <div className="grid h-full grid-cols-[16rem_minmax(0,1fr)] bg-stone-50 text-stone-800 dark:bg-stone-900 dark:text-stone-200">
      <Sidebar
        folders={folders}
        notes={notes}
        activePath={open?.path ?? null}
        onOpen={openNote}
        onCreate={createAndOpen}
        onRetry={loadNotes}
      />
      <main className="min-w-0 overflow-y-auto bg-white dark:bg-stone-950">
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
          <div key={open.path} className="view-enter">
            <NoteEditor
              path={open.path}
              title={open.title}
              initialNote={open.note}
              onOpen={openNote}
              onTitleSaved={loadNotes}
            />
          </div>
        ) : (
          <div className="view-enter flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
            <p className="text-lg font-medium">Pick a note to start writing</p>
            <p className="text-sm text-stone-500 dark:text-stone-400">
              Choose one from the sidebar, or use + beside a folder to create one.
            </p>
          </div>
        )}
      </main>
    </div>
  )
}
