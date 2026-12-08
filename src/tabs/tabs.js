import { movedPath } from '../pages/pageMoves.js'
import { readStored, writeStored } from '../vault/deviceStore.js'
import { spaceSide } from '../vault/sides.js'

// Browser-style tabs on desktop (docs/03 §4 item 10). Each tab holds a note (`kind` 'note'
// with its `path`), the Calendar ('calendar'), GitHub issues ('issues'), Settings
// ('settings'), Repository admin ('admin'), a space's Recent changes ('changes', its `path`
// the space's side, `space:<slug>`) or nothing yet ('new'). The state is
// `{ tabs: [{ id, kind, path, opener }], active: id, closed: [{ kind, path, index }] }`,
// `closed` newest first; each function returns a new state, leaving the one given as is.

export const NEW_TAB = { kind: 'new', path: null }
export const CALENDAR_TAB = { kind: 'calendar', path: null }
export const ISSUES_TAB = { kind: 'issues', path: null }
export const SETTINGS_TAB = { kind: 'settings', path: null }
export const ADMIN_TAB = { kind: 'admin', path: null }
export const noteTab = (path) => ({ kind: 'note', path })
export const changesTab = (slug) => ({ kind: 'changes', path: spaceSide(slug) })

// Kinds whose tab holds a `path` of its own.
const WITH_PATH = new Set(['note', 'changes'])

// Closed tabs kept for reopening, in memory only.
export const CLOSED_KEPT = 10

let lastId = 0
const made = ({ kind, path = null }, opener = null) => {
  lastId += 1
  return { id: `t${lastId}`, kind, path, opener }
}

// One tab holding `target`.
export function startTabs(target = NEW_TAB) {
  const tab = made(target)
  return { tabs: [tab], active: tab.id, closed: [] }
}

export const activeTab = (state) =>
  state.tabs.find((tab) => tab.id === state.active) ?? state.tabs[0]

const indexOf = (state, id) => state.tabs.findIndex((tab) => tab.id === id)

// `target` in the active tab, in place of what it held.
export function showInActive(state, target) {
  const tabs = state.tabs.map((tab) =>
    tab.id === state.active ? { ...tab, kind: target.kind, path: target.path ?? null } : tab,
  )
  return { ...state, tabs }
}

// `target` in a new tab, made active when `activate`. A New tab goes last; a page goes after
// the active tab and those opened from it, so pages opened one after another keep their order.
export function openTab(state, target, activate) {
  const page = target.kind !== 'new'
  const tab = made(target, page ? state.active : null)
  let at = state.tabs.length
  if (page) {
    at = indexOf(state, state.active) + 1
    while (state.tabs[at]?.opener === state.active) at += 1
  }
  const tabs = [...state.tabs.slice(0, at), tab, ...state.tabs.slice(at)]
  return { ...state, tabs, active: activate ? tab.id : state.active }
}

// The first tab holding `target` made active, or `target` in a new active tab when none is.
export function focusOrOpen(state, target) {
  const path = target.path ?? null
  const held = state.tabs.find((tab) => tab.kind === target.kind && tab.path === path)
  return held ? activateTab(state, held.id) : openTab(state, target, true)
}

export function activateTab(state, id) {
  return indexOf(state, id) < 0 || state.active === id ? state : { ...state, active: id }
}

// The next tab (`step` 1) or the previous (-1), round from the ends.
export function stepTab(state, step) {
  const count = state.tabs.length
  const at = (indexOf(state, state.active) + step + count) % count
  return activateTab(state, state.tabs[at].id)
}

// Tab `number` 1 to 8, or the last for 9; as it was when there is no such tab.
export function numberedTab(state, number) {
  const tab = number === 9 ? state.tabs.at(-1) : state.tabs[number - 1]
  return tab ? activateTab(state, tab.id) : state
}

// Without tab `id`, kept for reopening unless empty. The tab to its right becomes active if
// it was, else the one to its left; the last tab closing leaves one New tab.
export function closeTab(state, id) {
  const at = indexOf(state, id)
  if (at < 0) return state
  const gone = state.tabs[at]
  const closed =
    gone.kind === 'new'
      ? state.closed
      : [{ kind: gone.kind, path: gone.path, index: at }, ...state.closed].slice(0, CLOSED_KEPT)
  const tabs = state.tabs.filter((tab) => tab.id !== id)
  if (!tabs.length) return { ...startTabs(), closed }
  const active = state.active === id ? (tabs[at] ?? tabs[at - 1]).id : state.active
  return { tabs, active, closed }
}

// The tab closed last back where it was, active; as it was when none was closed.
export function reopenClosed(state) {
  const [last, ...closed] = state.closed
  if (!last) return state
  const tab = made(last)
  const at = Math.min(last.index, state.tabs.length)
  const tabs = [...state.tabs.slice(0, at), tab, ...state.tabs.slice(at)]
  return { tabs, active: tab.id, closed }
}

// Tab `id` moved to `index` (counted without it), the order of the others kept.
export function moveTab(state, id, index) {
  const at = indexOf(state, id)
  if (at < 0) return state
  const rest = state.tabs.filter((tab) => tab.id !== id)
  const to = Math.max(0, Math.min(index, rest.length))
  if (to === at) return state
  return { ...state, tabs: [...rest.slice(0, to), state.tabs[at], ...rest.slice(to)] }
}

// Tabs, open and closed, follow page `moves` (`[{ from, to }]`).
export function tabsAfterMoves(state, moves) {
  if (!moves.length) return state
  const follow = (tab) => (tab.kind === 'note' ? { ...tab, path: movedPath(tab.path, moves) } : tab)
  return { ...state, tabs: state.tabs.map(follow), closed: state.closed.map(follow) }
}

// Without the tabs, open and closed, of pages `gone(path)` says are gone (binned, deleted,
// on a side that closed), and of the other `kinds` given ('changes' for a space gone). The
// tab to the right of the active one becomes active if it went, else the one to its left;
// none left leaves one New tab.
export function closeTabsOf(state, gone, kinds = ['note']) {
  const goes = (tab) => kinds.includes(tab.kind) && gone(tab.path)
  const closed = state.closed.some(goes) ? state.closed.filter((tab) => !goes(tab)) : state.closed
  if (!state.tabs.some(goes)) return closed === state.closed ? state : { ...state, closed }
  const tabs = state.tabs.filter((tab) => !goes(tab))
  if (!tabs.length) return { ...startTabs(), closed }
  const at = indexOf(state, state.active)
  const stays = (tab) => !goes(tab)
  const active = stays(state.tabs[at])
    ? state.active
    : (state.tabs.slice(at + 1).find(stays) ?? state.tabs.slice(0, at).findLast(stays)).id
  return { tabs, active, closed }
}

// Kept per vault on the device, like pins: the tabs and which is active, never the closed.
const keyFor = (root) => `cortexmd.tabs:${root}`

const KINDS = new Set(['note', 'calendar', 'issues', 'settings', 'admin', 'changes', 'new'])
const valid = (tab) =>
  tab && KINDS.has(tab.kind) && (WITH_PATH.has(tab.kind) ? typeof tab.path === 'string' : true)

// The tabs kept for the vault at `root`, or one New tab when none were.
export function loadTabs(root, storage = window.localStorage) {
  const stored = readStored(storage, keyFor(root))
  const kept = Array.isArray(stored?.tabs) ? stored.tabs.filter(valid) : []
  if (!kept.length) return startTabs()
  const tabs = kept.map((tab) => made(WITH_PATH.has(tab.kind) ? tab : { kind: tab.kind }))
  const at = Number.isInteger(stored.active) ? stored.active : 0
  return { tabs, active: (tabs[at] ?? tabs[0]).id, closed: [] }
}

export function saveTabs(root, state, storage = window.localStorage) {
  writeStored(storage, keyFor(root), {
    tabs: state.tabs.map(({ kind, path }) => (WITH_PATH.has(kind) ? { kind, path } : { kind })),
    active: indexOf(state, state.active),
  })
}
