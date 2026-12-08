import { describe, expect, it } from 'vitest'
import {
  ADMIN_TAB,
  CALENDAR_TAB,
  CLOSED_KEPT,
  NEW_TAB,
  SETTINGS_TAB,
  activateTab,
  activeTab,
  changesTab,
  closeTab,
  closeTabsOf,
  focusOrOpen,
  loadTabs,
  moveTab,
  noteTab,
  numberedTab,
  openTab,
  reopenClosed,
  saveTabs,
  showInActive,
  startTabs,
  stepTab,
  tabsAfterMoves,
} from '../tabs.js'

// What each tab holds, in order, the active one marked with `*`.
const shape = (state) =>
  state.tabs.map((tab) => `${tab.id === state.active ? '*' : ''}${tab.path ?? tab.kind}`)

// Tabs holding `paths` ('calendar' and 'new' for those), the one at `active` shown.
function tabsOf(paths, active = 0) {
  const target = (path) =>
    path === 'calendar' ? CALENDAR_TAB : path === 'new' ? NEW_TAB : noteTab(path)
  let state = startTabs(target(paths[0]))
  for (const path of paths.slice(1)) {
    state = { ...state, tabs: [...state.tabs, startTabs(target(path)).tabs[0]] }
  }
  return activateTab(state, state.tabs[active].id)
}

class MemoryStorage {
  values = new Map()
  getItem(key) {
    return this.values.get(key) ?? null
  }
  setItem(key, value) {
    this.values.set(key, value)
  }
}

describe('opening', () => {
  it('starts with one New tab', () => {
    expect(shape(startTabs())).toEqual(['*new'])
  })

  it('shows a page in the active tab, keeping the tab', () => {
    const state = tabsOf(['a.md', 'b.md'], 1)
    const shown = showInActive(state, noteTab('c.md'))
    expect(shape(shown)).toEqual(['a.md', '*c.md'])
    expect(shown.active).toBe(state.active)
  })

  it('opens a page in a background tab after the active one', () => {
    const state = tabsOf(['a.md', 'b.md', 'c.md'], 0)
    expect(shape(openTab(state, noteTab('x.md'), false))).toEqual(['*a.md', 'x.md', 'b.md', 'c.md'])
  })

  it('keeps pages opened one after another in order', () => {
    let state = tabsOf(['a.md', 'b.md'], 0)
    state = openTab(state, noteTab('x.md'), false)
    state = openTab(state, noteTab('y.md'), false)
    expect(shape(state)).toEqual(['*a.md', 'x.md', 'y.md', 'b.md'])
  })

  it('switches to a page opened in a foreground tab', () => {
    const state = openTab(tabsOf(['a.md']), noteTab('a.md'), true)
    // The same page twice, as browsers allow.
    expect(shape(state)).toEqual(['a.md', '*a.md'])
  })

  it('puts a New tab last', () => {
    const state = openTab(tabsOf(['a.md', 'b.md'], 0), NEW_TAB, true)
    expect(shape(state)).toEqual(['a.md', 'b.md', '*new'])
  })

  it('opens Settings in a new tab after the active one when none holds it', () => {
    const state = focusOrOpen(tabsOf(['a.md', 'b.md'], 0), SETTINGS_TAB)
    expect(shape(state)).toEqual(['a.md', '*settings', 'b.md'])
  })

  it('switches to the tab already holding Settings, opening no other', () => {
    let state = focusOrOpen(tabsOf(['a.md', 'b.md'], 0), SETTINGS_TAB)
    state = activateTab(state, state.tabs[2].id)
    expect(shape(focusOrOpen(state, SETTINGS_TAB))).toEqual(['a.md', '*settings', 'b.md'])
  })

  it('opens Repository admin beside the active tab, then switches to it', () => {
    let state = focusOrOpen(tabsOf(['a.md', 'b.md'], 0), ADMIN_TAB)
    expect(shape(state)).toEqual(['a.md', '*admin', 'b.md'])
    state = activateTab(state, state.tabs[0].id)
    expect(shape(focusOrOpen(state, ADMIN_TAB))).toEqual(['a.md', '*admin', 'b.md'])
  })
})

describe('switching', () => {
  it('goes to the next and previous tab, round from the ends', () => {
    const state = tabsOf(['a.md', 'b.md', 'c.md'], 2)
    expect(shape(stepTab(state, 1))).toEqual(['*a.md', 'b.md', 'c.md'])
    expect(shape(stepTab(state, -1))).toEqual(['a.md', '*b.md', 'c.md'])
  })

  it.each([
    [1, ['*a.md', 'b.md', 'c.md']],
    [3, ['a.md', 'b.md', '*c.md']],
    [4, ['a.md', '*b.md', 'c.md']],
    [8, ['a.md', '*b.md', 'c.md']],
    [9, ['a.md', 'b.md', '*c.md']],
  ])('goes to tab %i, or the last for 9, staying when there is none', (number, expected) => {
    expect(shape(numberedTab(tabsOf(['a.md', 'b.md', 'c.md'], 1), number))).toEqual(expected)
  })

  it('stays as it is for a tab that is not there', () => {
    const state = tabsOf(['a.md'])
    expect(activateTab(state, 'gone')).toBe(state)
  })
})

describe('closing', () => {
  it('makes the tab to the right active when the active tab closes', () => {
    const state = tabsOf(['a.md', 'b.md', 'c.md'], 1)
    expect(shape(closeTab(state, state.active))).toEqual(['a.md', '*c.md'])
  })

  it('makes the tab to the left active when the last tab was active', () => {
    const state = tabsOf(['a.md', 'b.md', 'c.md'], 2)
    expect(shape(closeTab(state, state.active))).toEqual(['a.md', '*b.md'])
  })

  it('keeps the active tab when another closes', () => {
    const state = tabsOf(['a.md', 'b.md', 'c.md'], 2)
    expect(shape(closeTab(state, state.tabs[0].id))).toEqual(['b.md', '*c.md'])
  })

  it('leaves one New tab, never none', () => {
    const state = tabsOf(['a.md'])
    expect(shape(closeTab(state, state.active))).toEqual(['*new'])
  })

  it('reopens the last closed tab where it was, active', () => {
    let state = tabsOf(['a.md', 'b.md', 'calendar'], 0)
    state = closeTab(state, state.tabs[1].id)
    state = closeTab(state, state.tabs[1].id)
    expect(shape(state)).toEqual(['*a.md'])
    state = reopenClosed(state)
    expect(shape(state)).toEqual(['a.md', '*calendar'])
    state = reopenClosed(state)
    expect(shape(state)).toEqual(['a.md', '*b.md', 'calendar'])
    expect(reopenClosed(state)).toBe(state)
  })

  it('keeps no empty New tab to reopen', () => {
    const state = tabsOf(['a.md', 'new'], 1)
    expect(closeTab(state, state.active).closed).toEqual([])
  })

  it(`keeps the last ${CLOSED_KEPT} closed tabs`, () => {
    let state = tabsOf(['keep.md'])
    for (let n = 0; n <= CLOSED_KEPT; n += 1) {
      state = openTab(state, noteTab(`${n}.md`), false)
      state = closeTab(state, state.tabs[1].id)
    }
    expect(state.closed).toHaveLength(CLOSED_KEPT)
    expect(state.closed[0].path).toBe(`${CLOSED_KEPT}.md`)
    expect(state.closed.at(-1).path).toBe('1.md')
  })
})

describe('reordering', () => {
  it('moves a tab to an index, the others keeping their order', () => {
    const state = tabsOf(['a.md', 'b.md', 'c.md'], 0)
    expect(shape(moveTab(state, state.tabs[0].id, 2))).toEqual(['b.md', 'c.md', '*a.md'])
    expect(shape(moveTab(state, state.tabs[2].id, 0))).toEqual(['c.md', '*a.md', 'b.md'])
  })

  it('stays as it is when the place is the same, and holds a move past the end', () => {
    const state = tabsOf(['a.md', 'b.md'], 0)
    expect(moveTab(state, state.tabs[1].id, 1)).toBe(state)
    expect(shape(moveTab(state, state.tabs[0].id, 9))).toEqual(['b.md', '*a.md'])
  })
})

describe('following pages', () => {
  it('follows moves, open and closed tabs alike', () => {
    let state = tabsOf(['a.md', 'a/b.md', 'calendar', 'x.md'], 1)
    state = closeTab(state, state.tabs[3].id)
    const moves = [
      { from: 'a.md', to: 'server:a.md' },
      { from: 'a/b.md', to: 'server:a/b.md' },
      { from: 'x.md', to: 'y/x.md' },
    ]
    const moved = tabsAfterMoves(state, moves)
    expect(shape(moved)).toEqual(['server:a.md', '*server:a/b.md', 'calendar'])
    expect(moved.closed[0].path).toBe('y/x.md')
  })

  it('closes the tabs of binned pages, the right neighbour of the active one shown', () => {
    let state = tabsOf(['x.md', 'a.md', 'a/b.md', 'a/c.md', 'c.md'], 1)
    state = closeTab(state, state.tabs[3].id)
    const binned = closeTabsOf(state, (path) => path === 'a.md' || path.startsWith('a/'))
    expect(shape(binned)).toEqual(['x.md', '*c.md'])
    // A binned page's tab can't be reopened.
    expect(binned.closed).toEqual([])
  })

  it('shows the left neighbour when nothing is right of the active tab', () => {
    const state = tabsOf(['x.md', 'a.md', 'b.md'], 2)
    expect(shape(closeTabsOf(state, (path) => path !== 'x.md'))).toEqual(['*x.md'])
  })

  it('leaves one New tab when every tab goes, and stays as it is when none does', () => {
    const state = tabsOf(['a.md', 'calendar'], 0)
    expect(shape(closeTabsOf(state, () => true))).toEqual(['*calendar'])
    expect(shape(closeTabsOf(tabsOf(['a.md']), () => true))).toEqual(['*new'])
    expect(closeTabsOf(state, () => false)).toBe(state)
  })
})

describe('kept on the device', () => {
  const ROOT = '/home/me/Notes'

  it('restores the tabs and the active one, never the closed', () => {
    const storage = new MemoryStorage()
    let state = tabsOf(['a.md', 'calendar', 'new', 'server:b.md'], 3)
    state = closeTab(state, state.tabs[0].id)
    state = openTab(state, SETTINGS_TAB, false)
    state = openTab(state, ADMIN_TAB, false)
    saveTabs(ROOT, state, storage)
    const restored = loadTabs(ROOT, storage)
    expect(shape(restored)).toEqual(['calendar', 'new', '*server:b.md', 'settings', 'admin'])
    expect(restored.closed).toEqual([])
    expect(shape(loadTabs('/other', storage))).toEqual(['*new'])
  })

  it('starts with one New tab from nothing kept, or anything unreadable', () => {
    const storage = new MemoryStorage()
    expect(shape(loadTabs(ROOT, storage))).toEqual(['*new'])
    storage.setItem(`cortexmd.tabs:${ROOT}`, '{"tabs": "a.md"}')
    expect(shape(loadTabs(ROOT, storage))).toEqual(['*new'])
    storage.setItem(`cortexmd.tabs:${ROOT}`, 'not json')
    expect(shape(loadTabs(ROOT, storage))).toEqual(['*new'])
  })

  it('drops tabs it can’t read and an active index out of range', () => {
    const storage = new MemoryStorage()
    const kept = {
      tabs: [{ kind: 'note' }, { kind: 'note', path: 'a.md' }, { kind: 'x' }],
      active: 7,
    }
    storage.setItem(`cortexmd.tabs:${ROOT}`, JSON.stringify(kept))
    expect(shape(loadTabs(ROOT, storage))).toEqual(['*a.md'])
  })
})

describe('a space’s Recent changes', () => {
  it('gets one tab per space, kept on the device', () => {
    let state = tabsOf(['a.md'])
    state = focusOrOpen(state, changesTab('team'))
    state = focusOrOpen(state, changesTab('other'))
    state = focusOrOpen(state, changesTab('team'))
    expect(shape(state)).toEqual(['a.md', '*space:team', 'space:other'])
    const storage = new MemoryStorage()
    saveTabs('/root', state, storage)
    expect(shape(loadTabs('/root', storage))).toEqual(['a.md', '*space:team', 'space:other'])
  })

  it('closes with its space when asked to', () => {
    let state = focusOrOpen(tabsOf(['space:team:a.md', 'b.md']), changesTab('team'))
    const gone = (path) => path === 'space:team' || path.startsWith('space:team:')
    expect(shape(closeTabsOf(state, gone))).toEqual(['*space:team', 'b.md'])
    state = closeTabsOf(state, gone, ['note', 'changes'])
    expect(shape(state)).toEqual(['*b.md'])
  })
})

describe('the active tab', () => {
  it('is the one marked active', () => {
    const state = tabsOf(['a.md', 'b.md'], 1)
    expect(activeTab(state).path).toBe('b.md')
  })
})
