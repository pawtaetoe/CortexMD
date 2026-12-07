import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { copyText } from './ui/clipboard.js'
import { BinPanel } from './sidebar/BinPanel.jsx'
import { BottomNav } from './sidebar/BottomNav.jsx'
import { CalendarView } from './calendar/CalendarView.jsx'
import { CaptureSheet } from './panels/CaptureSheet.jsx'
import { CommandPalette } from './panels/CommandPalette.jsx'
import { linkedFromAfterMoves } from './editor/components/LinkedFrom.jsx'
import { NoteEditor } from './editor/components/NoteEditor.jsx'
import { NotePicker } from './editor/components/NotePicker.jsx'
import { PageMenu } from './sidebar/PageMenu.jsx'
import { RenamedNotice, hasRenames, renamedSummary, renamesOf } from './panels/RenamedNotice.jsx'
import { SettingsPanel } from './panels/SettingsPanel.jsx'
import { Sidebar } from './sidebar/Sidebar.jsx'
import { VaultPanel } from './vault/VaultPanel.jsx'
import { isLinkJump } from './editor/extensions/linkJump.js'
import { foldsWith } from './pages/folds.js'
import { noteToReopen, rememberNote, rememberedAfterMoves } from './pages/lastNote.js'
import { dismissNetworkNotice, networkSummary, showsNetworkNotice } from './vault/networkNotice.js'
import { loadNoteWidth, noteWidthSize, saveNoteWidth } from './pages/noteWidth.js'
import { fontStyleVars } from './pages/noteFont.js'
import { pinnedNotes, togglePin } from './pages/pins.js'
import { recentNotes, recentsAfterVisit } from './pages/recents.js'
import { usePageStores } from './pages/usePageStores.js'
import {
  canMoveTo,
  discardPage,
  isWithin,
  movedPath,
  movesFromRenames,
  pathsAfterMoves,
  relocatePage,
} from './pages/pageMoves.js'
import {
  PALETTE_SHORTCUT,
  isPaletteShortcut,
  isTemplate,
  paletteCommands,
  templateCommands,
} from './panels/palette.js'
import { TemplateDialog } from './panels/TemplateDialog.jsx'
import { FolderView } from './folders/FolderView.jsx'
import { ViewSwitch } from './folders/ViewSwitch.jsx'
import { hasSubPages, nextView, viewsWith } from './pages/pageViews.js'
import { requestReview } from './review/reviewPrompt.js'
import {
  binPage,
  captureShared,
  createNote,
  createSubPage,
  duplicatePage,
  errorMessage,
  listNotes,
  movePage,
  onAppResumed,
  onVaultChanged,
  openToday,
  readNote,
  reopenVault,
  revealPage,
  serverInfo,
} from './vault/vault.js'
import { SIDE_LABELS, plainPath, sideOf } from './vault/sides.js'
import { switchVault } from './vault/vaultSwitch.js'
import { useSyncStatus } from './vault/syncStatus.js'
import { isMobile, useCompact } from './ui/compact.js'
import { noteSource, showView } from './ui/viewTransition.js'

// Saves what the note's saver holds, waiting out a save queued behind one running.
async function saveAll(saver) {
  do await saver.flush()
  while (saver.running)
}

// Focuses `opener` once a page action's changes show; if it went away, `near` (found
// before the change), else the sidebar's first button.
function refocusFrom(opener, near = null) {
  requestAnimationFrame(() => {
    if (opener.isConnected) opener.focus()
    else if (near?.isConnected) near.focus()
    else document.querySelector('nav button')?.focus()
  })
}

// Where focus goes when a pinned row goes: the next or previous pinned page, else the
// page's row in the tree.
function nearPinnedRow(opener, path) {
  const row = opener.closest('[data-pinned] li')
  if (!row) return null
  const beside = row.nextElementSibling ?? row.previousElementSibling
  return (
    beside?.querySelector('button') ??
    document.querySelector(`nav [data-pinned] ~ * [data-note-link="${CSS.escape(path)}"]`) ??
    null
  )
}

// Sidebar plus the open note; the previous note stays until the next one has loaded.
// - `vault`: the open vault as vault.js `vaultInfo` gives it; null until it is known.
// - `initial`: after a switch, `{ items, last }` the new vault shows at once (see
//   `switchVault`); null at launch.
// - `onSwitched(result)`: another vault is open, with `switchVault`'s result.
export function App({ vault, initial, onSwitched }) {
  const [notes, setNotes] = useState(() =>
    initial?.items ? { status: 'ready', items: initial.items } : { status: 'loading', items: [] },
  )
  const [open, setOpen] = useState(() =>
    initial?.last
      ? { path: initial.last.entry.path, title: initial.last.entry.title, note: initial.last.note }
      : null,
  )
  const [openError, setOpenError] = useState(null)
  const [historyOpen, setHistoryOpen] = useState(false)
  // The calendar shows in place of a note, opened from the sidebar.
  const [calendarOpen, setCalendarOpen] = useState(false)
  // On a phone (docs/03 §5) the sidebar is a page of its own, the Pages tab, shown while
  // `pagesShown` and whenever nothing else is open.
  const compact = useCompact()
  const [pagesShown, setPagesShown] = useState(false)
  const [captureOpen, setCaptureOpen] = useState(false)
  // The Server side is open beside Local (docs/02 §4), so both show and lists say which
  // side each page is on.
  const [serverActive, setServerActive] = useState(false)
  const syncStatus = useSyncStatus(serverActive)
  useEffect(() => {
    serverInfo().then(
      (info) => setServerActive(Boolean(info?.active)),
      // Without it the app shows the Local side alone, as with no server.
      () => {},
    )
  }, [])

  // Resolves to the notes listed, or none if listing failed.
  const loadNotes = useCallback(async () => {
    try {
      const items = await listNotes()
      setNotes({ status: 'ready', items })
      return items
    } catch (error) {
      setNotes((current) => ({ ...current, status: 'error', error: errorMessage(error) }))
      return []
    }
  }, [])

  // A switched-in vault usually arrives with its list.
  useEffect(() => {
    if (!initial?.items) loadNotes()
  }, [initial, loadNotes])

  // This vault's pinned and recent pages, fonts and folded headings, kept on the device.
  const root = vault?.root
  const stores = usePageStores(root)
  const { pins, setPins, recents, setRecents, folds, setFolds, fonts, views, setViews } = stores
  const { afterMoves, forget, keepListed } = stores
  // The listed paths; the latest for `openNote`, so a page left after another app deleted or
  // moved it never turns recent once the pruning below has run.
  const listed = useMemo(() => new Set(notes.items.map((item) => item.path)), [notes.items])
  const listedNow = useRef(listed)
  useEffect(() => {
    listedNow.current = listed
  }, [listed])

  const openPath = useRef(initial?.last?.entry.path ?? null)
  // `focus` ('title' | 'rename' | 'body' | `{ link, snippet }`) puts the cursor in the note
  // once it shows, 'rename' selecting the title and `{ link }` landing on a link (see
  // NoteEditor); `panel` opens its history panel too ('history'), or Compare with the conflict
  // copy at `copy` (`{ compare: copy }`).
  // Resolves to whether the note is open.
  const openNote = useCallback(
    async (entry, focus, panel) => {
      const compare = panel?.compare ? { copy: panel.compare } : undefined
      // Reopening the open note would start a second saver over a stale base; a jump to a
      // link in it only moves there, and Compare opens over it.
      if (entry.path === openPath.current) {
        if (isLinkJump(focus)) setOpen((shown) => shown && { ...shown, focus })
        if (compare) setOpen((shown) => shown && { ...shown, compare })
        return true
      }
      try {
        const note = await readNote(entry.path)
        const left = openPath.current
        openPath.current = entry.path
        setRecents((recent) => recentsAfterVisit(recent, left, entry.path, listedNow.current))
        // A jump to a link scrolls the title away before the new view is captured, so it
        // crossfades with no morph.
        showView(
          () => {
            setOpenError(null)
            setCalendarOpen(false)
            setPagesShown(false)
            setOpen({ path: entry.path, title: entry.title, note, focus, compare })
            setHistoryOpen(panel === 'history')
          },
          isLinkJump(focus) ? null : noteSource(entry.path),
        )
        return true
      } catch (error) {
        setOpenError({ entry, message: errorMessage(error) })
        return false
      }
    },
    [setRecents],
  )

  // The vault reopens the note open now when it next opens; nothing is open yet before the
  // launch reopen.
  const launched = useRef(Boolean(initial))
  const openedPath = open?.path ?? null
  useEffect(() => {
    if (root && (openedPath || launched.current)) rememberNote(openedPath, root)
  }, [openedPath, root])

  const foldsChanged = useCallback(
    (keys) => setFolds((current) => foldsWith(current, openedPath, keys)),
    [openedPath, setFolds],
  )
  // The open note's `flush()` for fold changes still waiting, so a move or Bin takes them.
  const foldsRef = useRef(null)
  // In-app moves under way: their pins, fonts, folds and recents follow them only once each
  // is done.
  const movesUnderWay = useRef(0)
  // The vault's renames on opening (`vault.renamed`), and those the page stores followed.
  const openingRenames = vault?.renamed
  const [followedRenames, setFollowedRenames] = useState(null)
  // Their moves while the page stores have yet to follow them, else null.
  const launchMoves = useMemo(
    () =>
      openingRenames?.length && followedRenames !== openingRenames
        ? movesFromRenames([...listed], openingRenames)
        : null,
    [openingRenames, followedRenames, listed],
  )
  // Pages deleted or moved by another app take their pins, fonts, folds and recents with
  // them, so none lands on a later page at the same path. Pages renamed on opening keep
  // theirs, and the last note, as after a move; before the launch reopen below runs.
  useEffect(() => {
    if (notes.status !== 'ready' || movesUnderWay.current) return
    if (launchMoves) {
      setFollowedRenames(openingRenames)
      afterMoves(launchMoves)
      linkedFromAfterMoves(launchMoves)
      rememberedAfterMoves(root, launchMoves)
    }
    keepListed(listed)
  }, [notes, listed, keepListed, launchMoves, openingRenames, afterMoves, root])

  // On launch, once the list and the vault are known, the last note opens; a note opened
  // first wins.
  useEffect(() => {
    if (launched.current || notes.status !== 'ready' || !root) return
    launched.current = true
    const last = noteToReopen(notes.items, root)
    if (last && openPath.current === null) openNote(last)
  }, [notes, openNote, root])

  // Ctrl/⌘+K opens the palette from anywhere; inside it, the same keys close it.
  const [paletteOpen, setPaletteOpen] = useState(false)
  // While another vault opens, this one takes no new work.
  const [switching, setSwitching] = useState(false)
  const switchingNow = useRef(false)
  useEffect(() => {
    const onKeyDown = (event) => {
      if (isPaletteShortcut(event) && !switchingNow.current) {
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
  // Each listed conflict copy's `{ original }` (see vault.js `listNotes`).
  const conflicts = useMemo(
    () =>
      new Map(
        notes.items.filter((item) => item.conflict).map((item) => [item.path, item.conflict]),
      ),
    [notes.items],
  )
  // Pins renamed on opening show at their new paths with the list, so none fades in after.
  const pinnedItems = useMemo(
    () => pinnedNotes(launchMoves ? pathsAfterMoves(pins, launchMoves) : pins, notes.items),
    [pins, launchMoves, notes.items],
  )
  const recentItems = useMemo(
    () => recentNotes(recents, notes.items, openedPath),
    [recents, notes.items, openedPath],
  )
  const readOnly = Boolean(vault?.readOnly)
  // How the open page shows: its document, or its sub-pages' Table or Kanban (null: it has
  // none, so no choice).
  const pageView = hasSubPages(openedPath, titles) ? (views[openedPath] ?? 'document') : null
  const folderShown = pageView === 'table' || pageView === 'kanban'
  const templates = useMemo(
    () =>
      templateCommands(
        notes.items.filter((item) => isTemplate(item.path)),
        serverActive,
      ),
    [notes.items, serverActive],
  )
  const commands = useMemo(
    () =>
      paletteCommands({
        // History and Move work from the document.
        noteIsOpen: noteIsOpen && !folderShown,
        readOnly,
        mobile: isMobile,
        nextView: pageView && nextView(pageView),
        templates,
      }),
    [noteIsOpen, folderShown, readOnly, pageView, templates],
  )

  // The open note's saver, so a move can hold its saves.
  const saverRef = useRef(null)
  // The note being edited as page moves take it (`{ path, saver, retarget }`), or null.
  const editingNote = () => {
    const current = openPath.current
    const handle = saverRef.current
    // `path` last: the handle has its own `path()`.
    return current && handle ? { ...handle, path: current } : null
  }
  // Counts other apps' changes to the open note, so its history panel reloads.
  const [outsideChanges, setOutsideChanges] = useState(0)

  // Notes another app changed: the sidebar catches up, and the open note shows the new text
  // unless edits here are waiting, which then merge on their save (docs/03 §2).
  useEffect(() => {
    // The open note's saver, if it is still `path`'s: a note opening meanwhile has its own.
    const saverOf = (path) => {
      const handle = saverRef.current
      return openPath.current === path && handle?.path() === path ? handle.saver : null
    }
    const changed = async (paths) => {
      // The paths may be the next vault's; if this vault stays, they are caught up after.
      if (switchingNow.current) {
        missedChanges.current.push(...paths)
        return
      }
      loadNotes()
      const current = openPath.current
      if (!current || !paths.includes(current)) return
      setOutsideChanges((count) => count + 1)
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
    catchUp.current = changed
    return () => {
      listening.then((stop) => stop())
    }
  }, [loadNotes])
  // Changes heard while another vault was opening, and the handler to catch up on them.
  const missedChanges = useRef([])
  const catchUp = useRef(null)
  // Read out after a page action, as the row it started from changes or leaves.
  const [news, setNews] = useState('')
  // The last moves made, so the sidebar slides moved rows from their old places.
  const [lastMoves, setLastMoves] = useState([])
  // Moves `page` inside `parent` (null: the top level of `side`, the page's own when left
  // out); resolves to whether it moved.
  const movePageTo = useCallback(
    async (page, parent, side) => {
      const current = openPath.current
      const saver = saverRef.current?.saver
      let moves, notice
      try {
        ;({ moves, notice } = await relocatePage(
          page,
          parent,
          editingNote(),
          { readNote, movePage },
          side,
        ))
      } catch (error) {
        setOpenError({ entry: null, message: errorMessage(error) })
        return false
      }
      // Moved across, but not yet on the server: said plainly, the move standing.
      if (notice) setOpenError({ entry: null, message: notice })
      if (!moves.length) return true
      const now = current && movedPath(current, moves)
      // Opening another note meanwhile wins; its view is left alone.
      const stillOpen = () => openPath.current === current || openPath.current === now
      if (now !== current && stillOpen()) openPath.current = now
      const title = (path) => notes.items.find((item) => item.path === path)?.title
      const across = !parent && side && side !== sideOf(page)
      const where = parent
        ? `inside ${title(parent)}`
        : across
          ? `to ${SIDE_LABELS[side]}`
          : 'to the top level'
      setNews(`Moved ${title(page) ?? 'the page'} ${where}`)
      const failed = (error) => setOpenError({ entry: null, message: errorMessage(error) })
      movesUnderWay.current += 1
      // The open page at its new path, once read.
      let reopened = null
      try {
        try {
          if (current === null || !stillOpen()) {
            // No open page, or another opened meanwhile: nothing to read again.
          } else if (now !== current) {
            // The open page moved: what was typed during the move is saved at the new path
            // first, so the editor reopens there with it.
            await saver?.flush()
            reopened = await readNote(now)
          } else if (saver && !saver.hasUnsaved) {
            // Its links to the moved pages may have been rewritten on disk.
            const fresh = await readNote(current)
            const unchanged = openPath.current === current && !saver.hasUnsaved
            if (unchanged && fresh.rev !== saver.base.rev) saver.replaceWith(fresh)
          }
        } catch (error) {
          failed(error)
        }
        await loadNotes()
      } catch (error) {
        failed(error)
      } finally {
        // Every page store follows at once, in the same update as the new list and the open
        // page's new path, even if listing failed: a pinned row never drops out for a frame,
        // the font never falls back to the default, and the page reopens with its folds and
        // Linked from list. Fold changes still waiting go along first.
        foldsRef.current?.()
        afterMoves(moves)
        linkedFromAfterMoves(moves)
        setLastMoves(moves)
        if (reopened && openPath.current === now) {
          const active = document.activeElement
          const focus = active?.classList.contains('note-title')
            ? 'title'
            : active?.closest('.note-content')
              ? 'body'
              : undefined
          // A remount must not open Compare again.
          setOpen(
            (shown) => shown && { ...shown, path: now, note: reopened, focus, compare: undefined },
          )
        }
        movesUnderWay.current -= 1
      }
      return true
    },
    [loadNotes, notes.items, afterMoves],
  )
  // "Move page to…" for the open page: `{ page, anchor, returnTo }` while picking.
  const [moving, setMoving] = useState(null)
  const closeMoving = useCallback(() => {
    moving?.returnTo?.focus?.()
    setMoving(null)
  }, [moving])

  // A new page at the top of the vault (of `side`, Local when left out), or inside
  // `parentPath`.
  const createAndOpen = useCallback(
    async (parentPath, side) => {
      try {
        const entry = parentPath
          ? await createSubPage(parentPath, '')
          : await createNote(undefined, undefined, side)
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

  // Says the open note stays open, as what was typed there couldn't be saved.
  const keepUnsavedOpen = () =>
    setOpenError({
      entry: null,
      message: `Couldn’t save “${open?.title ?? 'the open page'}”, so it stays open. Your edits are still here.`,
    })
  // Shows the calendar in place of the open note, once what was typed there is saved.
  const showCalendar = async () => {
    const saver = saverRef.current?.saver
    if (saver) {
      await saveAll(saver)
      if (saver.hasUnsaved) {
        keepUnsavedOpen()
        return
      }
    }
    openPath.current = null
    showView(() => {
      setOpenError(null)
      setOpen(null)
      setHistoryOpen(false)
      setCalendarOpen(true)
      setPagesShown(false)
    })
  }

  // Opens the inbox page a capture went to, so what was saved shows; no cursor, so a
  // phone's keyboard stays down.
  const openCaptured = useCallback(
    async (path) => {
      const items = await loadNotes()
      const entry = items.find((item) => item.path === path) ?? { path, title: 'Inbox' }
      setNews(`Saved to ${entry.title}`)
      // Already open, the note only needs bringing to the front.
      if (entry.path === openPath.current) showView(() => setPagesShown(false))
      else await openNote(entry)
    },
    [loadNotes, openNote],
  )
  // Shows the open page as `view` (docs/03 §4 item 3), remembered on this device. Its
  // document is saved before the Table or Kanban shows, and read again on the way back.
  const chooseView = async (view) => {
    const path = openPath.current
    if (!path || view === pageView) return
    let note = null
    if (view === 'document') {
      try {
        note = await readNote(path)
      } catch (error) {
        setOpenError({ entry: null, message: errorMessage(error) })
        return
      }
    } else {
      const saver = saverRef.current?.saver
      if (saver) {
        await saveAll(saver)
        if (saver.hasUnsaved) {
          keepUnsavedOpen()
          return
        }
      }
    }
    if (openPath.current !== path) return
    showView(() => {
      setViews((current) => viewsWith(current, path, view))
      if (note)
        setOpen((shown) => shown && { ...shown, note, focus: undefined, compare: undefined })
    })
  }
  // Opens a page just made by Today or a template, the cursor in its text.
  const openMade = async (entry) => {
    const items = await loadNotes()
    return openNote(items.find((item) => item.path === entry.path) ?? entry, 'body')
  }
  // A page from a template, being named: `{ path, title }` of the template.
  const [templating, setTemplating] = useState(null)

  const openCapturedNow = useRef(openCaptured)
  useEffect(() => {
    openCapturedNow.current = openCaptured
  }, [openCaptured])
  // On a phone, what other apps shared to CortexMD is captured when the window starts and
  // whenever the app comes back to the foreground (docs/03 §5).
  useEffect(() => {
    if (!isMobile) return undefined
    const take = async () => {
      try {
        const paths = await captureShared()
        if (paths.length) await openCapturedNow.current(paths.at(-1))
      } catch (error) {
        setOpenError({
          entry: null,
          message: `Couldn’t save what you shared. ${errorMessage(error)}`,
        })
      }
    }
    take()
    const listening = onAppResumed(take)
    return () => {
      listening.then((stop) => stop())
    }
  }, [])

  // Moves `page` with its sub-pages to the Bin; the open note closes if it was among them.
  const discard = async (page) => {
    const current = openPath.current
    await discardPage(page, editingNote(), { readNote, binPage })
    // Its pins, fonts, folds and recents go too, so none lands on a page later made at the
    // same path; fold changes still waiting go first.
    foldsRef.current?.()
    forget(page)
    if (current && isWithin(current, page) && openPath.current === current) {
      openPath.current = null
      showView(() => {
        setOpen(null)
        setHistoryOpen(false)
      })
    }
    setNews(`Moved ${titles.get(page) ?? 'the page'} to the Bin`)
    await loadNotes()
  }

  // How wide notes are, for every note; picked in a page's ⋯ menu or in Settings.
  const [noteWidth, setNoteWidth] = useState(loadNoteWidth)
  const chooseWidth = useCallback((width) => {
    setNoteWidth(width)
    saveNoteWidth(width)
  }, [])
  // Settings, opened from the sidebar: `{ anchor, opener }` while open.
  const [settingsView, setSettingsView] = useState(null)
  const closeSettings = useCallback(() => {
    settingsView?.opener.focus()
    setSettingsView(null)
  }, [settingsView])
  // The open page's optional properties, for its ⋯ menu (see NoteEditor `pageRef`).
  const pageRef = useRef(null)
  // A page's ⋯ menu, from the sidebar or the page: `{ path, anchor, opener, missing }`
  // while open.
  const [pageMenu, setPageMenu] = useState(null)
  const openPageMenu = useCallback((path, opener) => {
    const { left, top, bottom } = opener.getBoundingClientRect()
    const missing = path === openPath.current ? (pageRef.current?.missing() ?? []) : []
    // Its own button closes it again.
    setPageMenu((current) =>
      current?.opener === opener ? null : { path, opener, missing, anchor: { left, top, bottom } },
    )
  }, [])
  // Where in the sidebar the open menu came from, if there.
  const menuOpener = pageMenu?.opener
  const menuFrom = !menuOpener?.closest('nav')
    ? null
    : menuOpener.closest('[data-pinned]')
      ? 'pinned'
      : 'tree'
  const closePageMenu = useCallback(
    (returnFocus) => {
      if (returnFocus) pageMenu?.opener.focus()
      setPageMenu(null)
    },
    [pageMenu],
  )
  // Saves what was typed in the open note if it is `page` or one of its sub-pages, so a
  // read of the files has it; waits out a save queued behind one running. False when some
  // of it couldn't be saved.
  const saveOpenWithin = async (page) => {
    const current = openPath.current
    const saver = saverRef.current?.saver
    if (!current || !saver || !isWithin(current, page)) return true
    await saveAll(saver)
    return !saver.hasUnsaved
  }
  // Opens the page the conflict copy `copy` was kept from with Compare over it, once what was
  // typed in the copy is saved, so Compare shows it; the copy stays open if that save fails.
  const compareCopy = async (copy) => {
    const original = conflicts.get(copy)?.original
    if (!original) return
    if (!(await saveOpenWithin(copy))) {
      keepUnsavedOpen()
      return
    }
    const entry = { path: original, title: titles.get(original) ?? 'Untitled' }
    await openNote(entry, undefined, { compare: copy })
  }

  // The vault panel, from the vault button or the palette: `{ anchor, opener, picks }`,
  // `picks` counting requests to open the picker straight away (0: none).
  const [vaultView, setVaultView] = useState(null)
  const showVaultPanel = useCallback((opener, picking = false) => {
    const { left, top, bottom } = opener.getBoundingClientRect()
    setVaultView((current) => {
      if (current && !picking) return null
      const picks = picking ? (current?.picks ?? 0) + 1 : 0
      return { opener, picks, anchor: { left, top, bottom } }
    })
  }, [])
  const closeVaultPanel = useCallback(() => {
    vaultView?.opener.focus()
    setVaultView(null)
  }, [vaultView])
  // Switches to the vault `openNext` opens (vault.js `openChosenVault` or
  // `reopenVault`), once the open note's edits are saved; rejects, staying here, if
  // they or the vault can't.
  const openVault = async (openNext) => {
    switchingNow.current = true
    setSwitching(true)
    setPaletteOpen(false)
    setPageMenu(null)
    setBinView(null)
    setSettingsView(null)
    setMoving(null)
    const flushOpen = async () => {
      const saver = saverRef.current?.saver
      if (!saver) return
      await saveAll(saver)
      if (saver.hasUnsaved) {
        throw new Error(
          `Couldn’t save “${open?.title ?? 'the open page'}”, so this vault stays open. Your edits are still here.`,
        )
      }
    }
    try {
      const steps = { flushOpen, open: openNext, listNotes, readNote, noteToReopen }
      onSwitched(await switchVault(steps))
    } catch (error) {
      switchingNow.current = false
      setSwitching(false)
      const missed = missedChanges.current
      missedChanges.current = []
      if (missed.length) catchUp.current?.(missed)
      throw error
    }
  }
  const runPageAction = async (id) => {
    const { path, opener, anchor } = pageMenu
    // The menu stays, showing the width or font picked.
    if (id.startsWith('width-')) {
      chooseWidth(id.slice('width-'.length))
      return
    }
    const font = /^font-(style|size)-(.+)$/.exec(id)
    if (font) {
      fonts.choose(path, font[1], font[2])
      return
    }
    setPageMenu(null)
    if (id.startsWith('property-')) {
      pageRef.current?.add(id.slice('property-'.length))
      return
    }
    if (id === 'pin') {
      const title = titles.get(path) ?? 'the page'
      setNews(pins.includes(path) ? `Unpinned ${title}` : `Pinned ${title}`)
      const near = nearPinnedRow(opener, path)
      setPins((current) => togglePin(current, path))
      // An unpinned row's ⋯ goes with it.
      refocusFrom(opener, near)
      return
    }
    const entry = { path, title: titles.get(path) ?? 'Untitled' }
    const isOpen = path === openPath.current
    try {
      if (id === 'copy-path') {
        await navigator.clipboard.writeText(plainPath(path))
        setNews('Copied the file path')
        opener.focus()
      } else if (id === 'copy-contents') {
        await copyText(saveOpenWithin(path).then(async () => (await readNote(path)).body))
        setNews('Copied the page')
        opener.focus()
      } else if (id === 'duplicate') {
        await saveOpenWithin(path)
        const copy = await duplicatePage(path)
        await loadNotes()
        setNews(`Duplicated ${entry.title}`)
        await openNote(copy, 'rename')
      } else if (id === 'rename') {
        if (!isOpen) await openNote(entry, 'rename')
        else {
          const title = document.querySelector('.note-title')
          title?.focus()
          title?.select()
        }
      } else if (id === 'sub-page') {
        await createAndOpen(path)
      } else if (id === 'move') {
        setMoving({ page: path, anchor, returnTo: opener })
      } else if (id === 'history') {
        // The panel returns focus to whatever was focused when it opened.
        opener.focus()
        if (isOpen) setHistoryOpen(true)
        else await openNote(entry, undefined, 'history')
      } else if (id === 'compare') {
        // Compare returns focus to whatever was focused when it opened.
        opener.focus()
        await compareCopy(path)
      } else if (id === 'reveal') {
        await revealPage(path)
        opener.focus()
      } else if (id === 'bin') {
        await discard(path)
        // The row or page the menu came from may be gone with it.
        refocusFrom(opener)
      }
    } catch (error) {
      setOpenError({ entry: null, message: errorMessage(error) })
      refocusFrom(opener)
    }
  }

  // The Bin, opened from the sidebar: `{ anchor, opener }` while open.
  const [binView, setBinView] = useState(null)
  const closeBin = useCallback(() => {
    binView?.opener.focus()
    setBinView(null)
  }, [binView])
  const restored = useCallback(
    async (path) => {
      const entry = (await loadNotes()).find((item) => item.path === path)
      setNews(`Restored ${entry?.title ?? 'the page'}`)
      await openNote(entry ?? { path, title: 'Untitled' }, 'body')
    },
    [loadNotes, openNote],
  )

  // A switched-in vault shows with one fade of the whole window; notes opened after fade
  // as usual. Focus starts on the vault button, where the switch began.
  const [entering, setEntering] = useState(Boolean(initial))
  useEffect(() => {
    if (initial) document.querySelector('[data-vault-button]')?.focus()
  }, [initial])
  // The chosen vault couldn't open at launch: `{ message }` once Try again failed too.
  const [notice, setNotice] = useState(vault?.unavailable ? {} : null)
  // Pages renamed or left out on opening the vault, listed until dismissed.
  const [renames, setRenames] = useState(() => renamesOf(vault))
  // The vault is on a network drive, until dismissed for it on this device.
  const [networkNotice, setNetworkNotice] = useState(() => showsNetworkNotice(vault))
  const [noticeFor, setNoticeFor] = useState(vault)
  if (vault !== noticeFor) {
    setNoticeFor(vault)
    setNotice(vault?.unavailable ? {} : null)
    setRenames(renamesOf(vault))
    setNetworkNotice(showsNetworkNotice(vault))
  }
  // Read out through the status region already in place, so screen readers hear it.
  useEffect(() => {
    const said = [
      showsNetworkNotice(vault) && networkSummary(vault.name),
      renamedSummary(renamesOf(vault)),
    ].filter(Boolean)
    if (said.length) setNews(said.join(' '))
  }, [vault])
  // Focus goes on to the note, else the sidebar, not lost with a notice's button.
  const focusPastNotice = () =>
    (document.querySelector('.note-content') ?? document.querySelector('nav button'))?.focus()

  // Focus moves into the opened note; if nothing opens, it goes back to `returnTo`.
  const runPaletteAction = async (action, returnTo) => {
    if (action.kind === 'vault') {
      const button = document.querySelector('[data-vault-button]')
      if (button) showVaultPanel(button, true)
      return
    }
    if (action.kind === 'history') {
      // The panel returns focus to whatever was focused when it opened.
      returnTo?.focus?.()
      setHistoryOpen(true)
      return
    }
    if (action.kind === 'review') {
      returnTo?.focus?.()
      const path = openPath.current
      const saver = saverRef.current?.saver
      if (!saver) return
      const title = titles.get(path) ?? open?.title ?? 'Untitled'
      requestReview({ saver, path, title, mode: action.mode, serverActive }).then(
        () => setNews('Copied the review prompt for your agent'),
        (error) => setOpenError({ entry: null, message: errorMessage(error) }),
      )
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
    if (action.kind === 'view') {
      returnTo?.focus?.()
      await chooseView(action.view)
      return
    }
    if (action.kind === 'template') {
      setTemplating({ path: action.path, title: action.title })
      return
    }
    if (action.kind === 'today') {
      try {
        const path = await openToday()
        // Already open, it only needs bringing to the front.
        if (path === openPath.current) showView(() => setPagesShown(false))
        else if (!(await openMade({ path, title: 'Today' }))) returnTo?.focus?.()
      } catch (error) {
        setOpenError({ entry: null, message: `Couldn’t open Today. ${errorMessage(error)}` })
        returnTo?.focus?.()
      }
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

  // On a phone, the page list shows in place of the main area.
  const pagesOnly = compact && (pagesShown || (!open && !calendarOpen))
  const sidebar = (
    <Sidebar
      vault={vault}
      readOnly={readOnly}
      calendarOpen={calendarOpen}
      onCalendar={showCalendar}
      vaultOpen={Boolean(vaultView)}
      onVault={(opener) => showVaultPanel(opener)}
      pinned={pinnedItems}
      settingsOpen={Boolean(settingsView)}
      onSettings={(opener) => {
        const { left, top, bottom } = opener.getBoundingClientRect()
        setSettingsView((current) => (current ? null : { opener, anchor: { left, top, bottom } }))
      }}
      notes={notes}
      activePath={open?.path ?? null}
      onOpen={openNote}
      onCreate={createAndOpen}
      onMove={movePageTo}
      moves={lastMoves}
      onRetry={loadNotes}
      onPageMenu={openPageMenu}
      // Only the row whose ⋯ opened the menu shows it open.
      menuPath={menuFrom === 'tree' ? pageMenu.path : null}
      pinnedMenuPath={menuFrom === 'pinned' ? pageMenu.path : null}
      onBin={(opener, side) => {
        const { left, top, bottom } = opener.getBoundingClientRect()
        setBinView((current) =>
          current?.opener === opener ? null : { opener, side, anchor: { left, top, bottom } },
        )
      }}
      serverActive={serverActive}
      syncStatus={syncStatus}
    />
  )

  return (
    <>
      <div
        // Dims a moment while another vault opens, and takes no clicks or keys meanwhile.
        inert={switching}
        aria-busy={switching}
        onAnimationEnd={(event) => event.target === event.currentTarget && setEntering(false)}
        // The sidebar narrows to its old width only in a narrow window; a phone stacks the
        // view over its bottom navigation.
        className={`${
          compact ? 'flex flex-col' : 'grid grid-cols-[clamp(16rem,30vw,24rem)_minmax(0,1fr)]'
        } h-full bg-stone-50 text-stone-800 transition-opacity duration-[120ms] dark:bg-stone-900 dark:text-stone-200 ${
          switching ? 'opacity-70' : ''
        } ${entering ? 'vault-enter' : ''}`}
      >
        {compact ? (
          // Kept mounted while hidden, so the list keeps its place and folds.
          <div
            hidden={!pagesOnly}
            className="view-enter grid min-h-0 flex-1 grid-rows-[minmax(0,1fr)]"
          >
            {sidebar}
          </div>
        ) : (
          sidebar
        )}
        <p role="status" className="sr-only">
          {news}
        </p>
        {/* Hidden, not unmounted, behind the page list, so an open note keeps its edits. */}
        <div
          hidden={pagesOnly}
          className={`flex min-h-0 min-w-0 flex-col bg-white dark:bg-stone-950 ${compact ? 'flex-1' : ''}`}
        >
          {readOnly && (
            // Above the scroller, so it stays in view and full-height views keep their size.
            <div
              role="status"
              className="shrink-0 border-b border-indigo-200 bg-indigo-50 px-6 py-2.5 text-sm text-indigo-950 dark:border-indigo-900 dark:bg-indigo-950 dark:text-indigo-100"
            >
              <strong className="font-semibold">Read-only.</strong> A newer version of CortexMD made
              this vault, so you can read and search your notes here but not change them. Update
              CortexMD to edit them.
            </div>
          )}
          {/* A stable gutter: the page never shifts sideways when a scrollbar appears. */}
          <main
            style={{
              '--note-width': noteWidthSize(noteWidth),
              ...fontStyleVars(fonts.fontOf(openedPath)),
            }}
            // Focused fields scroll clear of the note's pinned page bar.
            className="min-h-0 min-w-0 flex-1 scroll-pt-11 overflow-y-auto [scrollbar-gutter:stable]"
          >
            {notice && vault?.unavailable && (
              <div
                role="status"
                className="mx-auto mt-6 flex max-w-(--note-width) flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950 dark:border-amber-900 dark:bg-amber-950 dark:text-amber-100"
              >
                <span className="min-w-0 flex-1 basis-64">
                  Couldn’t open “{vault.unavailable.name}”, so CortexMD opened “{vault.name}”
                  instead. {vault.unavailable.reason}
                  {notice.message && <span className="mt-1 block">{notice.message}</span>}
                </span>
                <span className="flex gap-1">
                  <button
                    type="button"
                    className={noticeButton}
                    onClick={(event) => {
                      const button = event.currentTarget
                      openVault(reopenVault).catch((error) => {
                        setNotice({ message: errorMessage(error) })
                        // The window took no focus while opening; it comes back once it does.
                        requestAnimationFrame(() => button.isConnected && button.focus())
                      })
                    }}
                  >
                    Try again
                  </button>
                  <button
                    type="button"
                    className={noticeButton}
                    onClick={() => {
                      const button = document.querySelector('[data-vault-button]')
                      if (button) showVaultPanel(button, true)
                    }}
                  >
                    Choose folder…
                  </button>
                  <button type="button" className={noticeButton} onClick={() => setNotice(null)}>
                    Dismiss
                  </button>
                </span>
              </div>
            )}
            {networkNotice && (
              <section
                aria-label="Network drive"
                className="mx-auto mt-6 flex max-w-(--note-width) flex-wrap items-start gap-x-3 gap-y-2 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950 dark:border-amber-900 dark:bg-amber-950 dark:text-amber-100"
              >
                <p className="min-w-0 flex-1 basis-64">{networkSummary(vault.name)}</p>
                <button
                  type="button"
                  className={noticeButton}
                  onClick={() => {
                    focusPastNotice()
                    dismissNetworkNotice(vault.root)
                    setNetworkNotice(false)
                  }}
                >
                  Dismiss
                </button>
              </section>
            )}
            {hasRenames(renames) && (
              <RenamedNotice
                renames={renames}
                onDismiss={() => {
                  focusPastNotice()
                  setRenames(renamesOf(null))
                }}
              />
            )}
            {openError && (
              <div
                role="alert"
                className="mx-auto mt-6 flex max-w-(--note-width) items-center gap-3 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-900 dark:border-red-900 dark:bg-red-950 dark:text-red-100"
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
            {calendarOpen ? (
              <CalendarView
                version={notes.items}
                readOnly={readOnly}
                labelSides={serverActive}
                onOpen={openNote}
                onChanged={loadNotes}
                onNews={setNews}
              />
            ) : open && folderShown ? (
              // The pane's height: the Table and board scroll inside, under the page bar.
              <div key={open.path} className="view-enter note-view h-full">
                <FolderView
                  path={open.path}
                  title={titles.get(open.path) ?? open.title}
                  icon={icons.get(open.path)}
                  view={pageView}
                  onView={chooseView}
                  titles={titles}
                  version={notes.items}
                  readOnly={readOnly}
                  onOpen={openNote}
                  onCreate={createAndOpen}
                  onChanged={loadNotes}
                  onNews={setNews}
                  onPageMenu={(opener) => openPageMenu(open.path, opener)}
                  pageMenuOpen={Boolean(
                    pageMenu && pageMenu.path === open.path && !pageMenu.opener.closest('nav'),
                  )}
                />
              </div>
            ) : open ? (
              // At least the pane's height, so the note's blank space below its text fills it.
              <div key={open.path} className="view-enter note-view flex min-h-full flex-col">
                <NoteEditor
                  viewSwitch={pageView && <ViewSwitch view={pageView} onChange={chooseView} />}
                  path={open.path}
                  title={open.title}
                  initialNote={open.note}
                  focus={open.focus}
                  historyOpen={historyOpen}
                  onHistoryOpenChange={setHistoryOpen}
                  onOpen={openNote}
                  onTitleSaved={loadNotes}
                  onNoteCreated={loadNotes}
                  onCopyBinned={(copy) => {
                    forget(copy)
                    loadNotes()
                  }}
                  titles={titles}
                  icons={icons}
                  saverRef={saverRef}
                  pageRef={pageRef}
                  outsideChanges={outsideChanges}
                  folds={folds[open.path]}
                  onFoldsChange={foldsChanged}
                  foldsRef={foldsRef}
                  root={root}
                  readOnly={readOnly}
                  labelSides={serverActive}
                  compareRequest={open.compare}
                  copyOf={conflicts.get(open.path)}
                  onCompareCopy={() =>
                    compareCopy(open.path).catch((error) =>
                      setOpenError({ entry: null, message: errorMessage(error) }),
                    )
                  }
                  onPageMenu={(opener) => openPageMenu(open.path, opener)}
                  pageMenuOpen={Boolean(
                    pageMenu && pageMenu.path === open.path && !pageMenu.opener.closest('nav'),
                  )}
                />
              </div>
            ) : (
              <div className="view-enter note-view flex h-full flex-col items-center justify-center gap-2 px-6 text-center">
                <p className="text-lg font-medium">Pick a note to start writing</p>
                <p className="text-sm text-stone-500 dark:text-stone-400">
                  Choose one from the sidebar, {readOnly ? '' : 'use New page to start one, '}or
                  press{' '}
                  <kbd className="rounded border border-stone-300 px-1 font-sans text-xs dark:border-stone-600">
                    {PALETTE_SHORTCUT}
                  </kbd>{' '}
                  to search.
                </p>
              </div>
            )}
          </main>
        </div>
        {compact && (
          <BottomNav
            current={pagesOnly ? 'pages' : calendarOpen ? 'calendar' : null}
            readOnly={readOnly}
            onPages={() => showView(() => setPagesShown(true))}
            onSearch={() => setPaletteOpen(true)}
            onCapture={() => setCaptureOpen(true)}
            onCalendar={() =>
              calendarOpen ? showView(() => setPagesShown(false)) : showCalendar()
            }
          />
        )}
        {captureOpen && (
          <CaptureSheet
            onSaved={(path) => {
              setCaptureOpen(false)
              openCaptured(path).catch((error) =>
                setOpenError({ entry: null, message: errorMessage(error) }),
              )
            }}
            onClose={() => setCaptureOpen(false)}
          />
        )}
        {templating && (
          <TemplateDialog
            template={templating}
            onCreated={(entry) => {
              setTemplating(null)
              openMade(entry).catch((error) =>
                setOpenError({ entry: null, message: errorMessage(error) }),
              )
            }}
            onClose={() => setTemplating(null)}
          />
        )}
        {paletteOpen && (
          <CommandPalette
            commands={commands}
            recent={recentItems}
            titles={titles}
            labelSides={serverActive}
            onRun={runPaletteAction}
            onClose={() => setPaletteOpen(false)}
          />
        )}
        {pageMenu && (
          <PageMenu
            path={pageMenu.path}
            anchor={pageMenu.anchor}
            opener={pageMenu.opener}
            width={noteWidth}
            font={fonts.fontOf(pageMenu.path)}
            pinned={pins.includes(pageMenu.path)}
            missing={pageMenu.missing}
            copyOf={conflicts.get(pageMenu.path)?.original}
            readOnly={readOnly}
            onRun={runPageAction}
            onClose={closePageMenu}
          />
        )}
        {settingsView && (
          <SettingsPanel
            anchor={settingsView.anchor}
            opener={settingsView.opener}
            width={noteWidth}
            onWidth={chooseWidth}
            font={fonts.defaults}
            onFont={fonts.chooseDefault}
            onServerChange={(info) => {
              setServerActive(Boolean(info.active))
              loadNotes()
            }}
            onClose={closeSettings}
          />
        )}
        {binView && (
          <BinPanel
            // Each side's Bin loads its own.
            key={binView.side ?? 'local'}
            side={binView.side}
            anchor={binView.anchor}
            opener={binView.opener}
            onRestored={restored}
            onClose={closeBin}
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
      {/* Outside the window part that goes inert, so it can say a vault is opening. */}
      {vaultView && (
        <VaultPanel
          // Each request to pick starts over with the picker.
          key={vaultView.picks}
          vault={vault}
          anchor={vaultView.anchor}
          opener={vaultView.opener}
          picking={vaultView.picks > 0}
          onOpen={openVault}
          onCurrent={() => setNotice(null)}
          onClose={closeVaultPanel}
        />
      )}
    </>
  )
}

const noticeButton =
  'rounded-md px-2 py-1 font-medium transition-colors duration-[120ms] hover:bg-amber-100 focus-visible:outline-2 focus-visible:outline-amber-500 dark:hover:bg-amber-900'
