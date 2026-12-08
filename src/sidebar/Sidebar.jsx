import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { ancestorKeys, buildNoteTree, shareNodes } from '../pages/noteTree.js'
import { canMoveTo } from '../pages/pageMoves.js'
import { READ_ONLY_HINT } from '../pages/readOnlyHint.js'
import { searchDetail, useNoteSearch } from '../panels/search.js'
import { FlipGroup } from '../ui/FlipGroup.jsx'
import { openOnClick } from '../tabs/openIntent.js'
import { sideLabel, sideOf, spaceSide } from '../vault/sides.js'
import { useSyncStatus } from '../vault/syncStatus.js'
import { ROLE_LABELS, spaceReadOnly, spaceReadOnlyHint } from '../spaces/spaceRoles.js'
import { editingText } from '../spaces/useSpaces.js'
import { badge } from '../ui/badge.js'
import { SyncIndicator } from './SyncIndicator.jsx'

// The drag data type of a sidebar page, so other drags (files, text) are ignored.
const PAGE_DRAG = 'application/x-cortex-page'
const NO_SPACES = []
const NO_PRESENCE = new Map()

// The vault as the user arranged it: plain pages nested under pages (docs/01 §1).
// - `onCreate(parentPath?, side?)`: a new page at the top (of `side`), or inside `parentPath`.
// - `onMove(page, parent, side?)`: a page dragged inside `parent`, or to the top level (null)
//   of `side`, given while both sides show.
// - `moves`: the last moves made (`[{ from, to }]`), so moved rows slide from their old
//   places; rows that shift as the list or pins change slide too.
// - `onPageMenu(path, button)`: opens a page's ⋯ menu; `menuPath` is the page whose is open
//   from the tree, `pinnedMenuPath` from Pinned.
// - `onBin(button, side?)`: opens the Bin, or `side`'s while both sides show.
// - `serverActive`: the Server side is open, so Server and Local show as two sections,
//   Server first, each with its pages, New page and Bin (docs/03 §4), and search results
//   say which side each is on. The Server heading shows what sync is doing, followed here
//   so its updates render the sidebar alone.
// - `vault`: `{ name, root }` of the open vault, null until known; `onVault(button)` opens
//   its panel, which shows while `vaultOpen`.
// - `pinned`: listed notes pinned to the top, in pin order.
// - `onSettings()`: shows Settings in its tab, marked current while `settingsOpen`.
// - `onCalendar()`: shows the calendar in the main area, marked current while `calendarOpen`.
// - `onIssues()` (optional): shows GitHub issues likewise, current while `issuesOpen`.
// - `readOnly`: the vault can't be changed, so New page and the Bin are off, saying why, and
//   pages have no + and don't drag.
// - `spaces`: the shared spaces (vault/spaces.js `listSpaces`), shown while `serverActive` in
//   a Spaces group under Server, each a section like Server's with its role badge; a
//   viewer's or archived space is read-only. `onSpaceMenu(slug, button)` opens a space's ⋯
//   menu, open while `spaceMenuSlug` is its slug; `onNewSpace()` (left out for guests) makes
//   one.
// - `presence`: page path to the other members editing it (`[{ user, name }]`), each such
//   row marked with a dot.
// Memoized: it renders again only when a prop changes, not with every window update.
export const Sidebar = memo(function Sidebar({
  vault,
  readOnly = false,
  calendarOpen = false,
  onCalendar,
  issuesOpen = false,
  onIssues,
  vaultOpen,
  onVault,
  pinned = [],
  onSettings,
  settingsOpen,
  notes,
  activePath,
  onOpen,
  onCreate,
  onMove,
  moves,
  onRetry,
  onPageMenu,
  menuPath,
  pinnedMenuPath,
  onBin,
  serverActive = false,
  spaces = NO_SPACES,
  presence = NO_PRESENCE,
  onSpaceMenu,
  spaceMenuSlug = null,
  onNewSpace,
}) {
  const [query, setQuery] = useState('')
  const search = useNoteSearch(query)
  const syncStatus = useSyncStatus(serverActive)
  // One tree, or one per side while the Server side shows: Server, each space, Local.
  const built = useMemo(() => {
    if (!serverActive) return new Map([[undefined, buildNoteTree(notes.items)]])
    const sides = ['server', ...spaces.map((space) => spaceSide(space.slug)), 'local']
    const bySide = new Map(sides.map((side) => [side, []]))
    for (const item of notes.items) bySide.get(sideOf(item.path))?.push(item)
    return new Map(sides.map((side) => [side, buildNoteTree(bySide.get(side))]))
  }, [notes.items, serverActive, spaces])
  // Each tree keeps the nodes the list before had unchanged, so only changed rows render;
  // set during render, so a new list shows in the same frame.
  const [shown, setShown] = useState({ built, trees: built })
  let trees = shown.trees
  if (shown.built !== built) {
    trees = new Map(
      [...built].map(([side, tree]) => [side, shareNodes(shown.trees.get(side) ?? [], tree)]),
    )
    setShown({ built, trees })
  }
  // The page being dragged, and where it would land; shared, so a page can change sides.
  const [drag, setDrag] = useState(null)
  const searching = query.trim() !== ''
  // The page tree of `side` (undefined: the one tree), a section of its own while the
  // Server side shows; `space` for a space's.
  const treeOf = (side, space = null) => (
    <PageTree
      key={side ?? 'pages'}
      side={side}
      space={space}
      tree={trees.get(side)}
      notes={notes}
      readOnly={readOnly || Boolean(space && spaceReadOnly(space))}
      activePath={activePath}
      onOpen={onOpen}
      onCreate={onCreate}
      onMove={onMove}
      onRetry={onRetry}
      onPageMenu={onPageMenu}
      menuPath={menuPath}
      drag={drag}
      setDrag={setDrag}
      onBin={onBin}
      syncStatus={side === 'server' ? syncStatus : undefined}
      // Only spaces' pages have others editing them.
      presence={space ? presence : NO_PRESENCE}
      onSpaceMenu={onSpaceMenu}
      spaceMenuOpen={Boolean(space) && space.slug === spaceMenuSlug}
    />
  )

  return (
    <nav
      aria-label="Notes"
      className="flex min-h-0 flex-col gap-3 border-r border-stone-200/80 px-3 py-4 dark:border-stone-800"
    >
      <div className="flex items-center justify-between gap-2 pl-2">
        <button
          type="button"
          data-vault-button
          aria-haspopup="dialog"
          aria-expanded={Boolean(vaultOpen)}
          aria-label={vault ? `Vault ${vault.name}. Switch vaults` : 'Vaults'}
          title={vault?.root}
          onClick={(event) => onVault(event.currentTarget)}
          className="-ml-2 flex min-w-0 items-center gap-1 rounded-md px-2 py-1 text-sm pointer-coarse:py-3 font-semibold tracking-tight transition-colors duration-[120ms] hover:bg-stone-200/70 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:bg-stone-800"
        >
          <span className="truncate">{vault?.name ?? 'CortexMD'}</span>
          <span aria-hidden="true" className="text-[0.6rem] text-stone-400">
            ▾
          </span>
        </button>
        <button
          type="button"
          {...offWhen(readOnly)}
          onClick={() => !readOnly && onCreate()}
          className={`flex items-center gap-1 rounded-md px-2 py-1 text-sm text-stone-600 pointer-coarse:py-3 transition-colors duration-[120ms] hover:bg-stone-200/70 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-300 dark:hover:bg-stone-800 ${offClasses}`}
        >
          <span aria-hidden="true">+</span> New page
        </button>
      </div>
      <input
        type="search"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        placeholder="Search notes"
        aria-label="Search notes"
        className="rounded-lg border border-stone-200 bg-white px-3 py-1.5 text-sm outline-none pointer-coarse:py-3 pointer-coarse:text-base transition-colors duration-[120ms] placeholder:text-stone-400 focus:border-indigo-400 focus-visible:ring-2 focus-visible:ring-indigo-200 dark:border-stone-700 dark:bg-stone-900 dark:focus-visible:ring-indigo-900"
      />
      <button
        type="button"
        aria-current={calendarOpen ? 'page' : undefined}
        onClick={onCalendar}
        className={`${footerButton} -my-1 ${calendarOpen ? 'bg-stone-200/80 font-medium dark:bg-stone-800' : ''}`}
      >
        <CalendarIcon />
        Calendar
      </button>
      {onIssues && (
        <button
          type="button"
          aria-current={issuesOpen ? 'page' : undefined}
          onClick={onIssues}
          className={`${footerButton} -my-1 ${issuesOpen ? 'bg-stone-200/80 font-medium dark:bg-stone-800' : ''}`}
        >
          <IssuesIcon />
          Issues
        </button>
      )}
      <FlipGroup
        watch={[notes.items, pinned]}
        moves={moves}
        settled={notes.status === 'ready' && !searching}
        // No scroll anchoring, so rows slide where they show (WebView2 anchors by default).
        className="-mx-1 min-h-0 flex-1 overflow-y-auto px-1 [overflow-anchor:none]"
      >
        {searching ? (
          <SearchResults
            search={search}
            activePath={activePath}
            onOpen={onOpen}
            labelSides={serverActive}
          />
        ) : (
          <>
            {pinned.length > 0 && (
              <section data-pinned aria-labelledby="sidebar-pinned" className="mb-3">
                <h2 id="sidebar-pinned" className={sectionHeading}>
                  Pinned
                </h2>
                <ul>
                  {pinned.map((item) => (
                    <PinnedRow
                      key={item.path}
                      item={item}
                      active={item.path === activePath}
                      menuOpen={item.path === pinnedMenuPath}
                      onOpen={onOpen}
                      onPageMenu={onPageMenu}
                    />
                  ))}
                </ul>
              </section>
            )}
            {!serverActive ? (
              treeOf(undefined)
            ) : (
              <>
                {treeOf('server')}
                <SpacesGroup spaces={spaces} onNewSpace={onNewSpace}>
                  {spaces.map((space) => treeOf(spaceSide(space.slug), space))}
                </SpacesGroup>
                {treeOf('local')}
              </>
            )}
          </>
        )}
      </FlipGroup>
      <div className="flex flex-col">
        {/* Each side has its own Bin, by its heading, while both show. */}
        {!serverActive && (
          <button
            type="button"
            aria-haspopup={readOnly ? undefined : 'dialog'}
            {...offWhen(readOnly)}
            onClick={(event) => !readOnly && onBin(event.currentTarget)}
            className={`${footerButton} ${offClasses}`}
          >
            <BinIcon />
            Bin
          </button>
        )}
        <button
          type="button"
          aria-current={settingsOpen ? 'page' : undefined}
          onClick={onSettings}
          className={`${footerButton} ${settingsOpen ? 'bg-stone-200/80 font-medium dark:bg-stone-800' : ''}`}
        >
          <SettingsIcon />
          Settings
        </button>
      </div>
    </nav>
  )
})

// A pinned page: opens it, with its ⋯ menu as in the tree.
function PinnedRow({ item, active, menuOpen, onOpen, onPageMenu }) {
  return (
    <li
      data-flip={`pinned:${item.path}`}
      className={`group flex items-center rounded-md transition-colors duration-[120ms] ${
        active
          ? 'bg-stone-200/80 font-medium dark:bg-stone-800'
          : 'hover:bg-stone-200/50 dark:hover:bg-stone-800/60'
      }`}
    >
      <button
        type="button"
        aria-current={active ? 'page' : undefined}
        {...openOnClick((tab) => onOpen({ path: item.path, title: item.title, tab }))}
        data-note-link={item.path}
        className="min-w-0 flex-1 truncate py-1 pr-1 pl-2 text-left text-sm pointer-coarse:py-3 focus-visible:outline-2 focus-visible:outline-indigo-400"
      >
        <PageLabel page={item} />
      </button>
      <button
        type="button"
        aria-label={`Options for ${spokenTitle(item)}`}
        title="Unpin, copy and more"
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        onClick={(event) => onPageMenu(item.path, event.currentTarget)}
        className={`${rowAction} mr-1 ${menuOpen ? 'bg-stone-300/60 opacity-100 dark:bg-stone-700' : 'opacity-0'}`}
      >
        <span aria-hidden="true">⋯</span>
      </button>
    </li>
  )
}

// A page's title for its row's button labels, telling a conflict copy from its page.
const spokenTitle = (page) => (page.conflict ? `${page.title} (conflict copy)` : page.title)

// A page's icon and title; a conflict copy is marked, as it usually has its page's title.
function PageLabel({ page }) {
  const label = (
    <>
      {page.icon && (
        <span aria-hidden="true" className="mr-1.5">
          {page.icon}
        </span>
      )}
      {page.title}
    </>
  )
  if (!page.conflict) return label
  return (
    <span className="flex min-w-0 items-center gap-1.5">
      <span className="truncate">{label}</span>
      {/* Screen readers hear the two apart. */}
      <span className="sr-only">, </span>
      <span className="inline-flex shrink-0 items-center gap-1 rounded bg-amber-100 px-1.5 text-xs font-normal text-amber-900 dark:bg-amber-950 dark:text-amber-200">
        <CopyIcon />
        Conflict copy
      </span>
    </span>
  )
}

// Two overlapping pages, drawn in the text colour.
function CopyIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      className="size-3 shrink-0 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]"
    >
      <rect x="9" y="9" width="12" height="12" rx="2" />
      <path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1" />
    </svg>
  )
}

// Two chevrons meeting, drawn in the text colour.
function CollapseIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      className="size-3.5 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]"
    >
      <path d="m7 4 5 5 5-5M7 20l5-5 5 5" />
    </svg>
  )
}

// A gear, drawn in the text colour.
export function SettingsIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      className="size-4 shrink-0 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]"
    >
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" />
    </svg>
  )
}

// A calendar page, drawn in the text colour.
export function CalendarIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      className="size-4 shrink-0 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]"
    >
      <rect x="3" y="5" width="18" height="16" rx="2" />
      <path d="M3 10h18M8 3v4M16 3v4" />
    </svg>
  )
}

// An issue: a ring round a dot, drawn in the text colour.
export function IssuesIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      className="size-4 shrink-0 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]"
    >
      <circle cx="12" cy="12" r="9" />
      <circle cx="12" cy="12" r="1.5" className="fill-current" />
    </svg>
  )
}

// A shield, for Repository admin, drawn in the text colour.
export function AdminIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      className="size-4 shrink-0 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]"
    >
      <path d="M12 3 4 6v6c0 4.5 3.4 8 8 9 4.6-1 8-4.5 8-9V6Z" />
    </svg>
  )
}

// A clock, for a space's Recent changes, drawn in the text colour.
export function ChangesIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      className="size-4 shrink-0 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]"
    >
      <circle cx="12" cy="12" r="9" />
      <path d="M12 7v5l3 2" />
    </svg>
  )
}

// A bin, drawn in the text colour.
function BinIcon() {
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 24 24"
      className="size-4 shrink-0 fill-none stroke-current stroke-2 [stroke-linecap:round] [stroke-linejoin:round]"
    >
      <path d="M4 7h16M10 11v6M14 11v6M5 7l1 12a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2l1-12M9 7V4h6v3" />
    </svg>
  )
}

// The pages of the vault, or of one side while both show.
// - `side`: 'server' or 'local' while both show: a section that folds away, with its own New
//   page and Bin, whose heading takes a page dropped on it to the side's top level.
// - `drag`, `setDrag`: the page being dragged and where it would land (a page path, or
//   `top:<side>` for a top level), shared by both sides so a page can cross between them.
// - `onBin(button, side)`: opens the side's Bin.
// - `syncStatus`: the Server side's, shown beside its heading.
// - `space`: for a space's section, the space: its name, role badge and ⋯ menu
//   (`onSpaceMenu`, open while `spaceMenuOpen`) head it.
// - `presence`: as for Sidebar.
const PageTree = memo(function PageTree({
  tree,
  notes,
  readOnly,
  activePath,
  onOpen,
  onCreate,
  onMove,
  onRetry,
  onPageMenu,
  menuPath,
  side,
  drag,
  setDrag,
  onBin,
  syncStatus,
  space,
  presence,
  onSpaceMenu,
  spaceMenuOpen,
}) {
  const hint = space ? spaceReadOnlyHint(space) : READ_ONLY_HINT
  const [expanded, setExpanded] = useState(() => new Set())
  const [sideOpen, setOpen] = useState(() => !side || sideShown(side))
  const setSideOpen = (open) => {
    setOpen(open)
    keepSideShown(side, open)
  }
  // The open page's parents, and its side, unfold so it is always visible; set during
  // render, not in an effect, so the tree never shows a frame with the page hidden.
  const [shownPath, setShownPath] = useState(null)
  if (activePath !== shownPath) {
    setShownPath(activePath)
    const hidden = activePath ? ancestorKeys(activePath).filter((key) => !expanded.has(key)) : []
    if (hidden.length) setExpanded(new Set([...expanded, ...hidden]))
    if (side && activePath && sideOf(activePath) === side) setOpen(true)
  }
  // Stable, so a drag's unfold timer is not restarted by every render.
  const toggle = useCallback(
    (key) =>
      setExpanded((current) => {
        const next = new Set(current)
        if (!next.delete(key)) next.add(key)
        return next
      }),
    [],
  )

  // Drop targets: a page row, or the space around the tree (or a side's heading) for the
  // top level, kept as `topKey`.
  // - `over`: where the page would land (undefined for nowhere).
  // - `hovered`: the row key under the drag, target or not, so a folded row can unfold.
  // Updates keep the same state when nothing changed, so dragover does not re-render.
  const topKey = `top:${side ?? ''}`
  // The drag and `onMove` as last rendered, for the handlers, which stay the same so rows
  // that don't change skip rendering.
  const latest = useRef({ drag, onMove })
  useLayoutEffect(() => {
    latest.current = { drag, onMove }
  })
  const dragging = useMemo(() => {
    const landing = (target) => (target === null ? topKey : target)
    const point = (over, hovered) =>
      setDrag((current) =>
        !current || (current.over === over && current.hovered === hovered)
          ? current
          : { ...current, over, hovered },
      )
    return {
      start: (page) => setDrag({ page, over: undefined, hovered: null }),
      end: () => setDrag(null),
      // Whether the dragged page may land at `target`, the row `key` (null for the top
      // level); marks it as where it would land.
      enter: (target, key) => {
        const { drag: now } = latest.current
        if (!now || !canMoveTo(now.page, target, side)) return false
        point(landing(target), key)
        return true
      },
      leave: (target, key) => {
        const at = landing(target)
        setDrag((current) =>
          current && (current.over === at || current.hovered === key)
            ? {
                ...current,
                over: current.over === at ? undefined : current.over,
                hovered: current.hovered === key ? null : current.hovered,
              }
            : current,
        )
      },
      // Over a row that refuses the page, nothing shows as where it would land.
      refuse: (key) => point(undefined, key),
      drop: (target) => {
        const { drag: now, onMove: move } = latest.current
        if (!now || !canMoveTo(now.page, target, side)) return
        setDrag(null)
        // The new parent unfolds, so the page stays in sight.
        if (target) {
          setExpanded((current) => new Set([...current, target.replace(/\.md$/, '')]))
        }
        // With one side, calls stay as they were.
        if (side) move(now.page, target, side)
        else move(now.page, target)
      },
    }
  }, [side, topKey, setDrag])
  const dragPage = drag?.page ?? null
  const dragOver = drag?.over
  const dragHovered = drag?.hovered ?? null
  const dropZone = {
    onDragOver: (event) => {
      if (dragging.enter(null, null)) {
        event.preventDefault()
        event.dataTransfer.dropEffect = 'move'
      } else {
        dragging.refuse(null)
      }
    },
    onDragLeave: (event) => {
      if (!event.currentTarget.contains(event.relatedTarget)) dragging.leave(null, null)
    },
    onDrop: (event) => {
      event.preventDefault()
      dragging.drop(null)
    },
  }
  const targetTone =
    dragOver === topKey ? 'outline-indigo-300 dark:outline-indigo-700' : 'outline-transparent'

  const state =
    notes.status === 'loading' ? (
      <SkeletonRows />
    ) : notes.status === 'error' ? (
      <div role="alert" className="space-y-2 px-2 text-sm">
        <p>Couldn’t load your notes. {notes.error}</p>
        <button type="button" className={quietButton} onClick={onRetry}>
          Retry
        </button>
      </div>
    ) : tree.length === 0 ? (
      <p className="px-2 text-sm text-stone-500 dark:text-stone-400">
        {readOnly ? 'No pages yet.' : 'No pages yet. Use New page to start one.'}
      </p>
    ) : null
  const collapseAll = (
    <button
      type="button"
      aria-label={`Collapse all pages${side ? ` on ${space?.name ?? sideLabel(side)}` : ''}`}
      title="Collapse all"
      onClick={() => setExpanded(new Set())}
      className={`${rowAction} opacity-0 group-hover/pages:opacity-100`}
    >
      <CollapseIcon />
    </button>
  )
  const list = (
    <TreeLevel
      nodes={tree}
      depth={0}
      expanded={expanded}
      onToggle={toggle}
      activePath={activePath}
      onOpen={onOpen}
      onCreate={onCreate}
      dragging={dragging}
      dragPage={dragPage}
      dragOver={dragOver}
      dragHovered={dragHovered}
      onPageMenu={onPageMenu}
      menuPath={menuPath}
      readOnly={readOnly}
      presence={presence}
    />
  )

  if (!side) {
    if (state) return state
    return (
      <div
        {...dropZone}
        className={`min-h-full rounded-lg pb-8 outline-2 -outline-offset-2 transition-[outline-color] duration-[120ms] ${targetTone}`}
      >
        <div className="group/pages flex items-center justify-between pr-1">
          <h2 className={sectionHeading}>Pages</h2>
          {collapseAll}
        </div>
        {list}
      </div>
    )
  }
  const name = space?.name ?? sideLabel(side)
  const headingId = `sidebar-side-${side}`
  return (
    <section
      aria-labelledby={headingId}
      data-side={side}
      {...dropZone}
      className={`mb-2 rounded-lg pb-2 outline-2 -outline-offset-2 transition-[outline-color] duration-[120ms] ${targetTone}`}
    >
      <div className="group/pages flex items-center pr-1">
        <h2 className="flex min-w-0 flex-1 items-center gap-1">
          <button
            type="button"
            id={headingId}
            aria-expanded={sideOpen}
            onClick={() => setSideOpen(!sideOpen)}
            className={`${sectionHeading} flex min-w-0 items-center gap-1.5 rounded-md pt-1 pointer-coarse:py-3 focus-visible:outline-2 focus-visible:outline-indigo-400`}
          >
            <span
              aria-hidden="true"
              className={`text-[0.55rem] transition-transform duration-[120ms] motion-reduce:transition-none ${sideOpen ? 'rotate-90' : ''}`}
            >
              ▶
            </span>
            <span className="truncate">{name}</span>
          </button>
          {side === 'server' && <SyncIndicator status={syncStatus} />}
          {space && <SpaceBadges space={space} />}
        </h2>
        {collapseAll}
        {space && (
          <button
            type="button"
            aria-label={`Options for the space ${name}`}
            title="Members, recent changes and more"
            aria-haspopup="menu"
            aria-expanded={spaceMenuOpen}
            onClick={(event) => onSpaceMenu(space.slug, event.currentTarget)}
            className={`${rowAction} ${spaceMenuOpen ? 'bg-stone-300/60 opacity-100 dark:bg-stone-700' : 'opacity-0 group-hover/pages:opacity-100'}`}
          >
            <span aria-hidden="true">⋯</span>
          </button>
        )}
        <button
          type="button"
          aria-label={`New page on ${name}`}
          {...offWhen(readOnly, hint)}
          title={readOnly ? hint : `New page on ${name}`}
          onClick={() => !readOnly && onCreate(undefined, side)}
          className={`${rowAction} opacity-0 group-hover/pages:opacity-100 ${offClasses}`}
        >
          <span aria-hidden="true">+</span>
        </button>
        <button
          type="button"
          aria-label={`${name} Bin`}
          aria-haspopup={readOnly ? undefined : 'dialog'}
          {...offWhen(readOnly, hint)}
          title={readOnly ? hint : `${name} Bin`}
          onClick={(event) => !readOnly && onBin(event.currentTarget, side)}
          className={`${rowAction} opacity-0 group-hover/pages:opacity-100 ${offClasses}`}
        >
          <BinIcon />
        </button>
      </div>
      {/* Grows and shrinks to its content; `inert` keeps folded rows out of the tab order. */}
      <div
        inert={!sideOpen}
        className={`grid transition-[grid-template-rows] duration-200 ease-out motion-reduce:transition-none ${
          sideOpen ? 'grid-rows-[1fr]' : 'grid-rows-[0fr]'
        }`}
      >
        <div className="min-h-0 overflow-hidden">{state ?? list}</div>
      </div>
    </section>
  )
})

// The shared spaces under Server (docs/03 §4): a heading, each space's section, and New
// space at its foot (left out for guests, who can't make one). A guest with no spaces sees
// nothing of it.
function SpacesGroup({ spaces, onNewSpace, children }) {
  if (!spaces.length && !onNewSpace) return null
  return (
    <section data-spaces aria-labelledby="sidebar-spaces" className="mb-2">
      <h2 id="sidebar-spaces" className={sectionHeading}>
        Spaces
      </h2>
      {children}
      {!spaces.length && (
        <p className="px-2 pb-1 text-xs text-stone-500 dark:text-stone-400">
          Spaces hold pages you work on with others.
        </p>
      )}
      {onNewSpace && (
        <button type="button" onClick={onNewSpace} className={`${footerButton} w-full`}>
          <span aria-hidden="true" className="w-4 text-center">
            +
          </span>
          New space
        </button>
      )}
    </section>
  )
}

// A space's role, and Archived, beside its name.
function SpaceBadges({ space }) {
  return (
    <span className="flex shrink-0 gap-1">
      <span className={badge}>{ROLE_LABELS[space.role] ?? space.role}</span>
      {space.archived && <span className={badge}>Archived</span>}
    </span>
  )
}

// Whether `side`'s section shows unfolded, kept on the device; unfolded unless folded here.
const sideKey = (side) => `cortexmd.sideFolded.${side}`
function sideShown(side) {
  try {
    return window.localStorage.getItem(sideKey(side)) !== '1'
  } catch {
    // Storage blocked: unfolded.
    return true
  }
}
function keepSideShown(side, shown) {
  try {
    if (shown) window.localStorage.removeItem(sideKey(side))
    else window.localStorage.setItem(sideKey(side), '1')
  } catch {
    // Storage full or blocked: the fold holds until the app closes.
  }
}

// Indent per level, in rem.
const INDENT_REM = 0.75
// How long a drag rests on a folded page before it unfolds.
const UNFOLD_DELAY_MS = 600

function TreeLevel({ nodes, depth, ...rest }) {
  return (
    <ul>
      {nodes.map((node) => (
        <TreeNode key={node.key} node={node} depth={depth} {...rest} />
      ))}
    </ul>
  )
}

// Whether `path`, a page path or folder key, is `node`'s row or one under it.
function holds(node, path) {
  if (path === null || path === undefined) return false
  const key = path.replace(/\.md$/, '')
  return key === node.key || key.startsWith(`${node.key}/`)
}

// The keys `before` and `after` (Sets, or Maps compared by value) don't agree on; the last
// pair's, as every row compares the same two.
let lastChange = { before: null, after: null, keys: [] }
function changedKeys(before, after) {
  if (lastChange.before === before && lastChange.after === after) return lastChange.keys
  const differs = (key) =>
    before instanceof Map ? before.get(key) !== after.get(key) : !before.has(key)
  const keys = [...after.keys()].filter(differs)
  for (const key of before.keys()) if (!after.has(key)) keys.push(key)
  lastChange = { before, after, keys }
  return keys
}

// Props that say which rows are active, open, lifted and so on: a change re-renders only the
// rows it is about and the rows holding them.
const ROW_PATHS = new Set(['activePath', 'menuPath', 'dragPage', 'dragOver', 'dragHovered'])
const ROW_KEYS = new Set(['expanded', 'presence'])

// Whether a row renders the same with `next` as with `prev`.
function sameRow(prev, next) {
  for (const name of Object.keys(next)) {
    const before = prev[name]
    const after = next[name]
    if (before === after) continue
    if (ROW_PATHS.has(name)) {
      if (holds(next.node, before) || holds(next.node, after)) return false
    } else if (ROW_KEYS.has(name)) {
      if (changedKeys(before, after).some((key) => holds(next.node, key))) return false
    } else {
      return false
    }
  }
  return true
}

const TreeNode = memo(function TreeNode({
  node,
  depth,
  expanded,
  onToggle,
  activePath,
  onOpen,
  onCreate,
  dragging,
  dragPage,
  dragOver,
  dragHovered,
  onPageMenu,
  menuPath,
  readOnly,
  presence,
}) {
  const editors = node.path === null ? null : presence.get(node.path)
  const menuOpen = node.path !== null && node.path === menuPath
  const open = expanded.has(node.key)
  const hasChildren = node.children.length > 0
  const active = node.path !== null && node.path === activePath
  const target = node.path !== null && dragOver === node.path
  const rowTone = target
    ? 'bg-indigo-100 ring-1 ring-indigo-300 ring-inset dark:bg-indigo-950/70 dark:ring-indigo-700'
    : active
      ? 'bg-stone-200/80 font-medium dark:bg-stone-800'
      : 'hover:bg-stone-200/50 dark:hover:bg-stone-800/60'
  const lifted = dragPage !== null && dragPage === node.path
  // Held over a folded row, a page or a folder, a drag unfolds it so the page can go deeper.
  const unfoldOnHover = dragPage !== null && dragHovered === node.key && hasChildren && !open
  useEffect(() => {
    if (!unfoldOnHover) return undefined
    const timer = setTimeout(() => onToggle(node.key), UNFOLD_DELAY_MS)
    return () => clearTimeout(timer)
  }, [unfoldOnHover, onToggle, node.key])
  // Rows handle drags over them, so the top-level space behind never does.
  // A page row is what lifts; WebKit does not reliably drag a button.
  const dragProps =
    node.path === null || readOnly
      ? {}
      : {
          draggable: true,
          onDragStart: (event) => {
            event.dataTransfer.setData(PAGE_DRAG, node.path)
            event.dataTransfer.effectAllowed = 'move'
            dragging.start(node.path)
          },
          onDragEnd: dragging.end,
        }
  const dropProps = {
    onDragOver: (event) => {
      event.stopPropagation()
      if (node.path !== null && dragging.enter(node.path, node.key)) {
        event.preventDefault()
        event.dataTransfer.dropEffect = 'move'
      } else {
        dragging.refuse(node.key)
      }
    },
    onDragLeave: (event) => {
      if (!event.currentTarget.contains(event.relatedTarget)) {
        // A folder is never a target, so its leave clears only the hover.
        dragging.leave(node.path ?? undefined, node.key)
      }
    },
    onDrop: (event) => {
      event.stopPropagation()
      event.preventDefault()
      if (node.path !== null) dragging.drop(node.path)
    },
  }
  return (
    <li>
      <div
        // A page row by its path, which moves follow; a folder row by its key.
        data-flip={node.path ?? node.key}
        {...dragProps}
        {...dropProps}
        className={`group flex items-center rounded-md transition-[background-color,opacity] duration-[120ms] ${rowTone} ${
          lifted ? 'opacity-40' : ''
        }`}
        style={{ paddingLeft: `${depth * INDENT_REM}rem` }}
      >
        {hasChildren ? (
          <button
            type="button"
            aria-expanded={open}
            aria-label={`${open ? 'Hide' : 'Show'} pages inside ${spokenTitle(node)}`}
            onClick={() => onToggle(node.key)}
            className="flex h-6 w-5 shrink-0 items-center justify-center rounded text-stone-400 pointer-coarse:h-11 pointer-coarse:w-9 hover:text-stone-700 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:hover:text-stone-200"
          >
            <span
              aria-hidden="true"
              className={`text-[0.6rem] transition-transform duration-[120ms] motion-reduce:transition-none ${open ? 'rotate-90' : ''}`}
            >
              ▶
            </span>
          </button>
        ) : (
          <span aria-hidden="true" className="w-5 shrink-0 pointer-coarse:w-9" />
        )}
        {node.path === null ? (
          // A folder with no page of its own: it only groups what is inside.
          <button
            type="button"
            onClick={() => onToggle(node.key)}
            className="min-w-0 flex-1 truncate py-1 pr-2 text-left text-sm text-stone-500 pointer-coarse:py-3 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400"
          >
            {node.title}
          </button>
        ) : (
          <>
            <button
              type="button"
              aria-current={active ? 'page' : undefined}
              {...openOnClick((tab) => onOpen({ path: node.path, title: node.title, tab }))}
              data-note-link={node.path}
              className="min-w-0 flex-1 truncate py-1 pr-1 text-left text-sm pointer-coarse:py-3 focus-visible:outline-2 focus-visible:outline-indigo-400"
            >
              <PageLabel page={node} />
              {editors && <span className="sr-only">, {editingText(editors)}</span>}
            </button>
            {editors && (
              // Someone else is editing it (docs/06 §8); the words are the tooltip and are
              // read out with the title.
              <span
                aria-hidden="true"
                title={editingText(editors)}
                className="fade-enter mr-1 size-2 shrink-0 rounded-full bg-emerald-500 ring-2 ring-emerald-100 dark:bg-emerald-400 dark:ring-emerald-950"
              />
            )}
            <button
              type="button"
              aria-label={`Options for ${spokenTitle(node)}`}
              title="Copy, pin and more"
              aria-haspopup="menu"
              aria-expanded={menuOpen}
              onClick={(event) => onPageMenu(node.path, event.currentTarget)}
              className={`${rowAction} ${menuOpen ? 'bg-stone-300/60 opacity-100 dark:bg-stone-700' : 'opacity-0'}`}
            >
              <span aria-hidden="true">⋯</span>
            </button>
            {!readOnly && (
              <button
                type="button"
                aria-label={`Add a page inside ${spokenTitle(node)}`}
                title="Add a page inside"
                onClick={() => onCreate(node.path)}
                className={`${rowAction} mr-1 opacity-0 pointer-coarse:hidden`}
              >
                <span aria-hidden="true">+</span>
              </button>
            )}
          </>
        )}
      </div>
      {hasChildren && (
        // Grows and shrinks to its content; `inert` keeps hidden rows out of the tab order.
        <div inert={!open} className={`grid ${open ? 'grid-rows-[1fr]' : 'grid-rows-[0fr]'}`}>
          <div className="min-h-0 overflow-hidden">
            <TreeLevel
              nodes={node.children}
              depth={depth + 1}
              expanded={expanded}
              onToggle={onToggle}
              activePath={activePath}
              onOpen={onOpen}
              onCreate={onCreate}
              dragging={dragging}
              dragPage={dragPage}
              dragOver={dragOver}
              dragHovered={dragHovered}
              onPageMenu={onPageMenu}
              menuPath={menuPath}
              readOnly={readOnly}
              presence={presence}
            />
          </div>
        </div>
      )}
    </li>
  )
}, sameRow)

function SearchResults({ search, activePath, onOpen, labelSides }) {
  // Older results stay up while a new search runs; with none, show placeholders.
  if (search.status === 'idle' || (search.status === 'pending' && !search.results.length)) {
    return <SkeletonRows />
  }
  if (search.status === 'error') {
    return (
      <p role="alert" className="px-2 text-sm">
        Search failed. {search.error}
      </p>
    )
  }
  if (!search.results.length) {
    return <p className="px-2 text-sm text-stone-500 dark:text-stone-400">No notes match.</p>
  }
  return (
    <ul aria-label="Search results">
      {search.results.map((result, index) => (
        <NoteRow
          // A note can match twice: in its own text and in an attachment it embeds.
          key={`${index}:${result.path}`}
          item={result}
          active={result.path === activePath}
          onOpen={onOpen}
          detail={searchDetail(result, labelSides)}
        />
      ))}
    </ul>
  )
}

function NoteRow({ item, active, onOpen, detail }) {
  return (
    <li>
      <button
        type="button"
        aria-current={active ? 'page' : undefined}
        {...openOnClick((tab) => onOpen({ path: item.path, title: item.title, tab }))}
        className={`w-full rounded-md px-2 py-1 text-left text-sm transition-colors pointer-coarse:py-3 duration-[120ms] focus-visible:outline-2 focus-visible:outline-indigo-400 ${
          active
            ? 'bg-stone-200/80 font-medium dark:bg-stone-800'
            : 'hover:bg-stone-200/50 dark:hover:bg-stone-800/60'
        }`}
      >
        <span data-note-link={item.path} className="block truncate">
          {item.title}
        </span>
        {detail && (
          <span className="block truncate text-xs text-stone-500 dark:text-stone-400">
            {detail}
          </span>
        )}
      </button>
    </li>
  )
}

function SkeletonRows() {
  return (
    <ul aria-hidden="true" className="space-y-2 px-2 pt-1">
      {[70, 55, 80, 45].map((width) => (
        <li
          key={width}
          className="h-4 rounded bg-stone-200 dark:bg-stone-800"
          style={{ width: `${width}%` }}
        />
      ))}
    </ul>
  )
}

// A button a read-only vault or space turns off: still focusable, so its tooltip (`hint`)
// and screen readers say why.
function offWhen(off, hint = READ_ONLY_HINT) {
  return off ? { 'aria-disabled': true, title: hint } : {}
}

const offClasses =
  'aria-disabled:cursor-not-allowed aria-disabled:opacity-50 aria-disabled:hover:bg-transparent'

// A row's ⋯ and + buttons, shown while the row is hovered or they have focus.
const rowAction =
  'flex h-6 w-6 shrink-0 items-center justify-center rounded text-stone-500 pointer-coarse:size-11 pointer-coarse:opacity-100 transition-opacity duration-[120ms] hover:bg-stone-300/60 focus-visible:opacity-100 focus-visible:outline-2 focus-visible:outline-indigo-400 group-hover:opacity-100 dark:text-stone-400 dark:hover:bg-stone-700'

// Calendar, and Bin and Settings at the foot of the sidebar.
const footerButton =
  'flex items-center gap-2 rounded-md px-2 py-1 text-left text-sm text-stone-600 pointer-coarse:py-3 transition-colors duration-[120ms] hover:bg-stone-200/70 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-300 dark:hover:bg-stone-800'

// A section's name in the sidebar: Pinned, Pages.
const sectionHeading = 'px-2 pb-1 text-xs font-medium text-stone-500 dark:text-stone-400'

const quietButton =
  'rounded-md border border-stone-200 px-2 py-1 text-sm transition-colors duration-[120ms] hover:bg-stone-100 dark:border-stone-700 dark:hover:bg-stone-800'
