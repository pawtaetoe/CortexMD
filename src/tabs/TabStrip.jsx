import { memo, useEffect, useRef, useState } from 'react'
import { IS_APPLE } from '../panels/palette.js'
import {
  AdminIcon,
  CalendarIcon,
  ChangesIcon,
  IssuesIcon,
  SettingsIcon,
} from '../sidebar/Sidebar.jsx'
import { FlipGroup } from '../ui/FlipGroup.jsx'
import { sideLabel, sideOf } from '../vault/sides.js'

// The drag data type of a tab, so other drags (pages, files, text) are ignored.
const TAB_DRAG = 'application/x-cortex-tab'
const NO_MOVES = []
const MOD = IS_APPLE ? '⌘' : 'Ctrl+'

// The element id of tab `id`, which names the tab panel.
export const tabElementId = (id) => `tab-${id}`

// A tab's title for its label: the page's, "Calendar", "Issues", "Settings", "Repository
// admin", "Changes in <space>" or "New tab".
export function tabTitle(tab, titles) {
  if (tab.kind === 'changes') return `Changes in ${sideLabel(tab.path)}`
  if (tab.kind === 'calendar') return 'Calendar'
  if (tab.kind === 'issues') return 'Issues'
  if (tab.kind === 'settings') return 'Settings'
  if (tab.kind === 'admin') return 'Repository admin'
  if (tab.kind === 'new') return 'New tab'
  return titles.get(tab.path) ?? 'Untitled'
}

// The open tabs above the main area, on desktop (docs/03 §4 item 10): a tablist with one
// tab stop; ←/→, Home and End move along it, Enter or Space shows the tab, Delete closes it
// and Alt+←/→ moves it. Tabs drag to a new place too, and slide there.
// - `state`: tabs.js state; `ready`: the kept tabs are restored, so they show (before, the
//   strip keeps its height, empty).
// - `titles`, `icons`: every note's path to its title and to its icon.
// - `labelSides`: tooltips and screen readers name the side of each page.
// - `onSelect(id)`, `onClose(id)`, `onNew()`, `onMove(id, index)`: show, close, open a New
//   tab, or move tab `id` to `index`.
// Memoized: it renders again only when a prop changes, not with every window update.
export const TabStrip = memo(function TabStrip({
  state,
  ready,
  titles,
  icons,
  labelSides = false,
  onSelect,
  onClose,
  onNew,
  onMove,
}) {
  // The tab holding the tablist's tab stop, if not the active one.
  const [focusId, setFocusId] = useState(null)
  const { tabs } = state
  const stop = tabs.some((tab) => tab.id === focusId) ? focusId : state.active
  // The tab being dragged and the index it would land before.
  const [drag, setDrag] = useState(null)

  // A tab closed with Delete hands focus to the tab active after it.
  const refocus = useRef(false)
  // The active tab scrolls into sight.
  useEffect(() => {
    const element = document.getElementById(tabElementId(state.active))
    element?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' })
    if (refocus.current && document.activeElement === document.body) element?.focus()
    refocus.current = false
  }, [state.active, tabs])

  const focusTab = (tab) => document.getElementById(tabElementId(tab.id))?.focus()

  const onKeyDown = (event) => {
    const at = tabs.findIndex((tab) => tab.id === stop)
    if (at < 0) return
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key]
    if (step && event.altKey) {
      event.preventDefault()
      const to = at + step
      if (to >= 0 && to < tabs.length) onMove(tabs[at].id, to)
    } else if (step) {
      event.preventDefault()
      focusTab(tabs[(at + step + tabs.length) % tabs.length])
    } else if (event.key === 'Home' || event.key === 'End') {
      event.preventDefault()
      focusTab(event.key === 'Home' ? tabs[0] : tabs.at(-1))
    } else if (event.key === 'Delete') {
      event.preventDefault()
      refocus.current = true
      onClose(tabs[at].id)
    }
  }

  return (
    <div className="relative flex h-10 shrink-0 items-end bg-stone-50 pl-2 dark:bg-stone-900">
      {/* The strip's bottom edge, which the active tab covers, so it joins the page. */}
      <span
        aria-hidden="true"
        className="absolute inset-x-0 bottom-0 h-px bg-stone-200 dark:bg-stone-800"
      />
      <FlipGroup
        watch={[tabs]}
        moves={NO_MOVES}
        settled={ready}
        className="flex min-w-0 items-end overflow-x-auto [scrollbar-width:none]"
      >
        <div
          role="tablist"
          aria-label="Open pages"
          onKeyDown={onKeyDown}
          className="flex items-end gap-0.5"
        >
          {ready &&
            tabs.map((tab, index) => (
              <Tab
                key={tab.id}
                tab={tab}
                title={tabTitle(tab, titles)}
                icon={tab.kind === 'note' ? icons.get(tab.path) : null}
                side={labelSides && tab.kind === 'note' ? sideLabel(sideOf(tab.path)) : null}
                active={tab.id === state.active}
                stop={tab.id === stop}
                lifted={drag?.id === tab.id}
                marker={
                  !drag
                    ? null
                    : drag.before === index
                      ? 'start'
                      : drag.before === index + 1 && index === tabs.length - 1
                        ? 'end'
                        : null
                }
                onFocus={() => setFocusId(tab.id)}
                onSelect={() => onSelect(tab.id)}
                onClose={() => onClose(tab.id)}
                drag={{
                  start: (event) => {
                    event.dataTransfer.setData(TAB_DRAG, tab.id)
                    event.dataTransfer.effectAllowed = 'move'
                    setDrag({ id: tab.id, before: null })
                  },
                  over: (event) => {
                    if (!drag) return
                    event.preventDefault()
                    event.dataTransfer.dropEffect = 'move'
                    const { left, width } = event.currentTarget.getBoundingClientRect()
                    const before = event.clientX < left + width / 2 ? index : index + 1
                    if (before !== drag.before) setDrag({ ...drag, before })
                  },
                  drop: (event) => {
                    event.preventDefault()
                    if (!drag || drag.before === null) return
                    const from = tabs.findIndex((each) => each.id === drag.id)
                    setDrag(null)
                    onMove(drag.id, drag.before > from ? drag.before - 1 : drag.before)
                  },
                  end: () => setDrag(null),
                }}
              />
            ))}
        </div>
      </FlipGroup>
      <button
        type="button"
        aria-label="New tab"
        title={`New tab (${MOD}T)`}
        onClick={onNew}
        className="mb-1 ml-1 flex size-7 shrink-0 items-center justify-center rounded-md text-stone-500 transition-colors duration-[120ms] hover:bg-stone-200/70 hover:text-stone-800 focus-visible:outline-2 focus-visible:outline-indigo-400 dark:text-stone-400 dark:hover:bg-stone-800 dark:hover:text-stone-100"
      >
        <span aria-hidden="true" className="text-lg leading-none">
          +
        </span>
      </button>
    </div>
  )
})

// One tab: its icon and title, which show it, and a close button shown on hover and on the
// active tab. The active tab joins the page below it, raised, in bold, with an accent bar
// along its top, so colour is never the only cue.
function Tab({
  tab,
  title,
  icon,
  side,
  active,
  stop,
  lifted,
  marker,
  onFocus,
  onSelect,
  onClose,
  drag,
}) {
  const label = side ? `${title} (${side})` : title
  return (
    <div
      data-flip={tab.id}
      draggable
      onDragStart={drag.start}
      onDragOver={drag.over}
      onDrop={drag.drop}
      onDragEnd={drag.end}
      className={`group relative flex h-8 w-44 min-w-28 shrink items-center rounded-t-lg border border-b-0 transition-[background-color,opacity] duration-[120ms] ${
        active
          ? 'border-stone-200 bg-white text-stone-900 dark:border-stone-800 dark:bg-stone-950 dark:text-stone-100'
          : 'border-transparent text-stone-500 hover:bg-stone-200/60 dark:text-stone-400 dark:hover:bg-stone-800/60'
      } ${lifted ? 'opacity-40' : ''}`}
    >
      {active && (
        <span
          aria-hidden="true"
          className="absolute inset-x-2 top-0 h-0.5 rounded-full bg-indigo-500 dark:bg-indigo-400"
        />
      )}
      {marker && (
        <span
          aria-hidden="true"
          className={`absolute top-1.5 h-5 w-0.5 rounded-full bg-indigo-400 ${marker === 'start' ? '-left-px' : '-right-px'}`}
        />
      )}
      <button
        type="button"
        role="tab"
        id={tabElementId(tab.id)}
        aria-selected={active}
        aria-controls="tab-panel"
        tabIndex={stop ? 0 : -1}
        title={label}
        onFocus={onFocus}
        onClick={onSelect}
        // A middle-click closes the tab, as in browsers.
        onAuxClick={(event) => {
          if (event.button !== 1) return
          event.preventDefault()
          onClose()
        }}
        onMouseDown={(event) => event.button === 1 && event.preventDefault()}
        className={`flex h-full min-w-0 flex-1 items-center gap-1.5 rounded-t-lg pr-1 pl-3 text-left text-sm focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-indigo-400 ${
          active ? 'font-semibold' : ''
        }`}
      >
        {tab.kind === 'calendar' ? (
          <CalendarIcon />
        ) : tab.kind === 'issues' ? (
          <IssuesIcon />
        ) : tab.kind === 'settings' ? (
          <SettingsIcon />
        ) : tab.kind === 'admin' ? (
          <AdminIcon />
        ) : tab.kind === 'changes' ? (
          <ChangesIcon />
        ) : (
          icon && (
            <span aria-hidden="true" className="shrink-0">
              {icon}
            </span>
          )
        )}
        <span className="truncate">{title}</span>
        {side && <span className="sr-only">, on {side}</span>}
      </button>
      <button
        type="button"
        // Out of the tab order: Delete on the tab, or Ctrl/⌘+W, closes it from the keyboard.
        tabIndex={-1}
        aria-label={`Close ${title}`}
        title={`Close tab (${MOD}W)`}
        onClick={onClose}
        className={`mr-1.5 flex size-5 shrink-0 items-center justify-center rounded text-stone-500 transition-opacity duration-[120ms] hover:bg-stone-200 hover:text-stone-800 dark:text-stone-400 dark:hover:bg-stone-700 dark:hover:text-stone-100 ${
          active ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'
        }`}
      >
        <span aria-hidden="true">×</span>
      </button>
    </div>
  )
}
