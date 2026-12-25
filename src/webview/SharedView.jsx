import { useCallback, useEffect, useId, useRef, useState } from 'react'
import { trapTab } from '../ui/trapTab.js'
import { useEscapeKey } from '../ui/useEscapeKey.js'
import { useScrollLock } from '../ui/useScrollLock.js'
import { useStableCallback } from '../ui/useStableCallback.js'
import { ConflictNotice } from './ConflictNotice.jsx'
import { hashFor, pageFor } from './pageAddress.js'
import { PageOutline } from './PageOutline.jsx'
import { PageView } from './PageView.jsx'
import { SearchPanel } from './SearchPanel.jsx'
import { PRIMARY_BUTTON, QUIET_BUTTON } from './styles.js'
import { TreeNav } from './TreeNav.jsx'
import { useLinkEvents } from './useLinkEvents.js'
import { useSearch } from './useSearch.js'

// The link's level as the owner's Share dialog names it (docs/06 §10, Decided Defaults 3).
export const LEVEL_LABELS = {
  read: 'Read only',
  comment: 'Read and comment',
  write: 'Read, write and comment',
}

// The unlocked view: the "Shared by" header, the page tree with search, and the open page.
// On a phone the tree and search sit in a sheet opened from the bar at the bottom.
// - `unsaved`: text no save stored, `{ id, path, title, mine, reason }` each; see `PageSaver`.
// - `treeStale`: the last background read of the tree failed; `reloadTree()` tries again.
export function SharedView({
  api,
  identity,
  owner,
  level,
  tree,
  reloadTree,
  treeStale,
  unsaved,
  onUnsaved,
  onStored,
  onDismissUnsaved,
  onLost,
}) {
  const [hash, setHash] = useState(() => window.location.hash)
  const current = pageFor(hash, tree)
  // Whether a page was opened since the view came, so its title takes the focus.
  const [shown, setShown] = useState({ path: current, moved: false })
  if (shown.path !== current) setShown({ path: current, moved: true })
  const main = useRef(null)
  const [sheetOpen, setSheetOpen] = useState(false)
  // The last live update: `{ paths }` (null: anything), counted so each one is new.
  const [change, setChange] = useState(null)
  // The aside's search field on wider screens, and the sheet's while it is open.
  const asideSearch = useRef(null)
  const sheetSearch = useRef(null)
  // The open page's "On this page" headings, `{ headings, go(index) }`, from its editor.
  const [outline, setOutline] = useState(null)
  // Held here, not in the panels: the phone sheet unmounts them on closing.
  const search = useSearch(api, onLost)
  const [folds, setFolds] = useState(() => new Map())
  const fold = useCallback((path, open) => setFolds((now) => new Map(now).set(path, open)), [])

  useEffect(() => {
    const follow = () => setHash(window.location.hash)
    window.addEventListener('hashchange', follow)
    return () => window.removeEventListener('hashchange', follow)
  }, [])

  // Another page starts at its top, with focus in it for keyboard and screen readers. Its
  // title takes the focus once the page loads.
  useEffect(() => {
    if (!shown.moved) return
    window.scrollTo(0, 0)
    main.current?.focus({ preventScroll: true })
  }, [shown])

  const openPage = useCallback((path) => {
    if (window.location.hash !== hashFor(path)) window.location.hash = hashFor(path)
    setSheetOpen(false)
  }, [])

  useLinkEvents(
    api,
    (paths) => {
      reloadTree()
      setChange((last) => ({ paths, count: (last?.count ?? 0) + 1 }))
    },
    reloadTree,
  )

  const openSheet = (focusSearch) => {
    setSheetOpen(true)
    if (focusSearch) requestAnimationFrame(() => sheetSearch.current?.focus())
  }

  // "/" goes to search, as on docs sites: the aside's field, or the sheet's on a phone.
  const searchKey = useStableCallback((event) => {
    if (!isSearchKey(event)) return
    // Another dialog over the page keeps its keys.
    if (!sheetOpen && event.target.closest?.('[aria-modal="true"]')) return
    event.preventDefault()
    if (window.matchMedia?.(WIDE).matches) asideSearch.current?.focus()
    else openSheet(true)
  })
  useEffect(() => {
    document.addEventListener('keydown', searchKey)
    return () => document.removeEventListener('keydown', searchKey)
  }, [searchKey])

  const navigation = (inputRef) => (
    <SearchPanel search={search} onOpen={openPage} inputRef={inputRef}>
      <TreeNav tree={tree} current={current} folds={folds} onFold={fold} onOpen={openPage} />
    </SearchPanel>
  )
  const headings = outline?.headings ?? []
  const goToHeading = (index) => {
    setSheetOpen(false)
    outline.go(index)
  }

  return (
    <div className="view-enter flex min-h-dvh flex-col">
      {/* A button, not an in-page link: the address hash names the open page. */}
      <button
        type="button"
        onClick={() => main.current?.focus()}
        className={`sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50 ${PRIMARY_BUTTON}`}
      >
        Skip to page
      </button>
      <header className="sticky top-0 z-20 flex h-14 items-center gap-3 border-b border-stone-200/80 bg-white/95 px-4 dark:border-stone-800 dark:bg-stone-950/95">
        <p className="min-w-0 flex-1 truncate text-[0.9375rem] text-stone-600 dark:text-stone-300">
          Shared by <span className="font-semibold text-stone-900 dark:text-stone-50">{owner}</span>{' '}
          from CortexMD
        </p>
        <span className="shrink-0 rounded-full bg-stone-100 px-2.5 py-1 text-xs font-medium text-stone-700 dark:bg-stone-800 dark:text-stone-200">
          {LEVEL_LABELS[level] ?? LEVEL_LABELS.read}
        </span>
      </header>
      {treeStale && <StaleTreeNotice onRetry={() => reloadTree()} />}
      <div className="flex flex-1">
        {/* The outline keeps its own scroll at the bottom, so the tree above never moves. */}
        <aside className="sticky top-14 hidden h-[calc(100dvh-3.5rem)] w-72 shrink-0 flex-col border-r border-stone-200/80 bg-stone-50 md:flex dark:border-stone-800 dark:bg-stone-900">
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-3">
            {navigation(asideSearch)}
          </div>
          <PageOutline
            headings={headings}
            onGo={goToHeading}
            className="max-h-[40%] shrink-0 overflow-y-auto overscroll-contain border-t border-stone-200/80 p-3 dark:border-stone-800"
          />
        </aside>
        <main ref={main} tabIndex={-1} className="min-w-0 flex-1 pb-20 outline-none md:pb-0">
          {unsaved.length > 0 && (
            <div className="mx-auto max-w-(--note-width) px-6 pt-8">
              {unsaved.map(({ id, path, title, mine, reason }) => (
                <ConflictNotice
                  key={id}
                  mine={mine}
                  reason={reason}
                  title={title}
                  here={path === current}
                  onDismiss={() => onDismissUnsaved(id)}
                />
              ))}
            </div>
          )}
          <PageView
            key={current}
            api={api}
            identity={identity}
            path={current}
            tree={tree}
            level={level}
            change={change}
            focusTitle={shown.moved}
            onOpen={openPage}
            onOutline={setOutline}
            onUnsaved={onUnsaved}
            onStored={onStored}
            reloadTree={reloadTree}
            onLost={onLost}
          />
        </main>
      </div>
      {/* Thumb reach on a phone: the pages and search open from the bottom. */}
      <nav
        aria-label="Shared pages"
        className="fixed inset-x-0 bottom-0 z-20 flex gap-2 border-t border-stone-200 bg-white/95 px-3 pt-2 pb-[calc(0.5rem+env(safe-area-inset-bottom))] md:hidden dark:border-stone-800 dark:bg-stone-950/95"
      >
        <button type="button" onClick={() => openSheet(false)} className={`${QUIET_BUTTON} flex-1`}>
          Pages
        </button>
        <button type="button" onClick={() => openSheet(true)} className={`${QUIET_BUTTON} flex-1`}>
          Search
        </button>
      </nav>
      {sheetOpen && (
        <NavigationSheet onClose={() => setSheetOpen(false)}>
          {navigation(sheetSearch)}
          <PageOutline
            headings={headings}
            onGo={goToHeading}
            className="mt-3 border-t border-stone-200/80 pt-3 dark:border-stone-800"
          />
        </NavigationSheet>
      )}
    </div>
  )
}

// Tailwind's `md`: the aside shows and the phone sheet hides from this width.
const WIDE = '(min-width: 48rem)'

// A plain "/" typed outside any field. Shift is allowed: some layouts need it for "/".
function isSearchKey(event) {
  if (event.key !== '/' || event.defaultPrevented || event.isComposing) return false
  if (event.ctrlKey || event.metaKey || event.altKey) return false
  const typing = 'input, textarea, select, [contenteditable]:not([contenteditable="false"])'
  return !event.target.closest?.(typing)
}

// Over the view, below its header: the page list couldn't be read again, the page stays.
function StaleTreeNotice({ onRetry }) {
  return (
    <div
      role="status"
      className="flex min-h-11 items-center gap-2 border-b border-amber-200 bg-amber-50 px-4 text-sm text-amber-900 dark:border-amber-900 dark:bg-amber-950 dark:text-amber-100"
    >
      <span aria-hidden="true">⚠</span>
      <span className="flex-1">Couldn’t refresh the page list. This page stays open.</span>
      <button type="button" onClick={onRetry} className={`${QUIET_BUTTON} min-h-9 px-2`}>
        Try again
      </button>
    </div>
  )
}

// The tree and search over the page on a phone, closed by Close, Esc or a tap outside, then
// focus goes back to what opened it. Tab stays inside and the page behind doesn't scroll
// while it is open; widening the window past the phone layout closes it.
// - `onClose()`: closes it with no page opened; opening a page closes it from outside.
function NavigationSheet({ onClose, children }) {
  const panel = useRef(null)
  const closeButton = useRef(null)
  const [returnTo] = useState(() => document.activeElement)
  const id = useId()

  const close = useStableCallback(() => {
    onClose()
    returnTo?.focus?.()
  })

  // Focus moves in unless something inside, the search field, already took it.
  useEffect(() => {
    if (!panel.current.contains(document.activeElement)) closeButton.current?.focus()
  }, [])

  // Esc works wherever focus is while the sheet is open.
  useEscapeKey(close)
  useScrollLock()

  // Hidden from this width on, so it mustn't keep the page locked.
  const closeHidden = useStableCallback(onClose)
  useEffect(() => {
    const wide = window.matchMedia?.(WIDE)
    if (!wide) return
    if (wide.matches) closeHidden()
    const follow = (event) => event.matches && closeHidden()
    wide.addEventListener('change', follow)
    return () => wide.removeEventListener('change', follow)
  }, [closeHidden])

  return (
    <div
      className="fade-enter fixed inset-0 z-30 flex items-end bg-stone-950/30 md:hidden dark:bg-black/50"
      onMouseDown={(event) => event.target === event.currentTarget && close()}
    >
      <div
        ref={panel}
        role="dialog"
        aria-modal="true"
        aria-labelledby={`${id}-title`}
        onKeyDown={(event) => event.key === 'Tab' && trapTab(event, panel.current)}
        className="sheet-up-enter flex max-h-[85dvh] w-full flex-col rounded-t-2xl bg-white pb-[env(safe-area-inset-bottom)] shadow-2xl shadow-stone-900/20 dark:bg-stone-900"
      >
        <div className="flex items-center justify-between px-4 pt-3">
          <h2 id={`${id}-title`} className="text-base font-semibold">
            Pages
          </h2>
          <button ref={closeButton} type="button" onClick={close} className={QUIET_BUTTON}>
            Close
          </button>
        </div>
        <div className="overflow-y-auto overscroll-contain px-3 pt-2 pb-4">{children}</div>
      </div>
    </div>
  )
}
