// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Sidebar } from '../Sidebar.jsx'

const { searchNotes, serverStatus } = vi.hoisted(() => ({
  searchNotes: vi.fn(async () => []),
  serverStatus: vi.fn(async () => null),
}))
vi.mock('../../vault/vault.js', () => ({
  searchNotes,
  serverStatus,
  onSyncStatus: async () => () => {},
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const ITEMS = [
  { path: 'cortex.md', title: 'Cortex' },
  { path: 'cortex/sync.md', title: 'Sync' },
  { path: 'cortex/sync/merge.md', title: 'Merge' },
  { path: 'reading.md', title: 'Reading' },
]

let root, container, onOpen, onCreate

function render(props) {
  const sidebar = createElement(Sidebar, {
    notes: { status: 'ready', items: ITEMS },
    activePath: null,
    onOpen,
    onCreate,
    onRetry: () => {},
    ...props,
  })
  act(() => root.render(sidebar))
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onOpen = vi.fn()
  onCreate = vi.fn()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const button = (name) =>
  [...container.querySelectorAll('button')].find(
    (element) => (element.getAttribute('aria-label') ?? element.textContent.trim()) === name,
  )
// Page titles a keyboard or screen reader can reach: rows in collapsed sections are inert.
const reachable = () =>
  [...container.querySelectorAll('[aria-current], li button:not([aria-label])')]
    .filter((element) => !element.closest('[inert]'))
    .map((element) => element.textContent)

describe('Sidebar page menus and Bin', () => {
  it('opens a page’s ⋯ menu from its row and shows it as open', () => {
    const onPageMenu = vi.fn()
    render({ onPageMenu, menuPath: null })
    const options = button('Options for Reading')
    act(() => options.click())
    expect(onPageMenu).toHaveBeenCalledWith('reading.md', options)
    render({ onPageMenu, menuPath: 'reading.md' })
    expect(button('Options for Reading').getAttribute('aria-expanded')).toBe('true')
    expect(button('Options for Cortex').getAttribute('aria-expanded')).toBe('false')
  })

  it('opens the Bin from its button', () => {
    const onBin = vi.fn()
    render({ onBin })
    const bin = button('Bin')
    act(() => bin.click())
    expect(onBin).toHaveBeenCalledWith(bin)
  })

  it('shows Settings from its button below the Bin, marked current while it shows', () => {
    const onSettings = vi.fn()
    render({ onSettings })
    const settings = button('Settings')
    expect(button('Bin').compareDocumentPosition(settings)).toBe(Node.DOCUMENT_POSITION_FOLLOWING)
    act(() => settings.click())
    expect(onSettings).toHaveBeenCalledOnce()
    expect(settings.hasAttribute('aria-current')).toBe(false)
    render({ onSettings, settingsOpen: true })
    expect(button('Settings').getAttribute('aria-current')).toBe('page')
  })

  it('shows the calendar from its entry, marked current while it shows', () => {
    const onCalendar = vi.fn()
    render({ onCalendar })
    act(() => button('Calendar').click())
    expect(onCalendar).toHaveBeenCalledOnce()
    expect(button('Calendar').hasAttribute('aria-current')).toBe(false)
    render({ onCalendar, calendarOpen: true })
    expect(button('Calendar').getAttribute('aria-current')).toBe('page')
  })
})

describe('Sidebar', () => {
  it('lists top-level pages with no built-in sections', () => {
    render()
    expect(reachable()).toEqual(['Cortex', 'Reading'])
    // Only the user's own pages: no Projects, Areas or other built-in groups.
    const headings = [...container.querySelectorAll('h2')].map((each) => each.textContent)
    expect(headings).toEqual(['Pages'])
  })

  it('shows pinned pages above the tree, opening them on click', () => {
    render({ pinned: [{ path: 'reading.md', title: 'Reading' }] })
    const pinned = container.querySelector('section[aria-labelledby="sidebar-pinned"]')
    expect(pinned.textContent).toContain('Reading')
    act(() =>
      [...pinned.querySelectorAll('button')].find((each) => each.textContent === 'Reading').click(),
    )
    expect(onOpen).toHaveBeenCalledWith({ path: 'reading.md', title: 'Reading' })
  })

  it('shows only the row whose ⋯ opened the menu as open', () => {
    render({ pinned: [{ path: 'reading.md', title: 'Reading' }], pinnedMenuPath: 'reading.md' })
    const expanded = [...container.querySelectorAll('[aria-label="Options for Reading"]')].map(
      (each) => each.getAttribute('aria-expanded'),
    )
    expect(expanded).toEqual(['true', 'false'])
  })

  it('marks conflict copies in the tree and Pinned, and only them, opening them as usual', () => {
    const copy = { path: 'reading.conflict-d.md', title: 'Reading', conflict: { original: null } }
    render({
      notes: { status: 'ready', items: [...ITEMS, copy] },
      pinned: [copy, { path: 'reading.md', title: 'Reading' }],
    })
    const titles = [...container.querySelectorAll('[data-note-link]')].map(
      (link) => link.textContent,
    )
    expect(titles).toEqual([
      'Reading, Conflict copy',
      'Reading',
      'Cortex',
      'Sync',
      'Merge',
      'Reading',
      'Reading, Conflict copy',
    ])
    const labels = [...container.querySelectorAll('button[aria-label*="Reading"]')].map((each) =>
      each.getAttribute('aria-label'),
    )
    expect(labels).toEqual([
      'Options for Reading (conflict copy)',
      'Options for Reading',
      'Options for Reading',
      'Add a page inside Reading',
      'Options for Reading (conflict copy)',
      'Add a page inside Reading (conflict copy)',
    ])
    act(() => button('Reading, Conflict copy').click())
    expect(onOpen).toHaveBeenCalledWith({ path: copy.path, title: 'Reading' })
  })

  it('collapses every page at once', () => {
    render()
    act(() => button('Show pages inside Cortex').click())
    expect(reachable()).toEqual(['Cortex', 'Sync', 'Reading'])
    act(() => button('Collapse all pages').click())
    expect(reachable()).toEqual(['Cortex', 'Reading'])
  })

  it('shows and hides the pages inside a page', () => {
    render()
    const toggle = button('Show pages inside Cortex')
    act(() => toggle.click())
    expect(toggle.getAttribute('aria-expanded')).toBe('true')
    expect(reachable()).toEqual(['Cortex', 'Sync', 'Reading'])
    act(() => button('Hide pages inside Cortex').click())
    expect(reachable()).toEqual(['Cortex', 'Reading'])
  })

  it('unfolds the parents of the open page', () => {
    render({ activePath: 'cortex/sync/merge.md' })
    expect(reachable()).toEqual(['Cortex', 'Sync', 'Merge', 'Reading'])
    expect(container.querySelector('[aria-current="page"]').textContent).toBe('Merge')
  })

  it('creates a top-level page or one inside a page', () => {
    render()
    // The `+` before the label is decoration, hidden from screen readers.
    act(() => button('+ New page').click())
    expect(onCreate).toHaveBeenLastCalledWith()
    act(() => button('Add a page inside Reading').click())
    expect(onCreate).toHaveBeenLastCalledWith('reading.md')
  })

  it('opens a page on click', () => {
    render()
    act(() => button('Reading').click())
    expect(onOpen).toHaveBeenCalledWith({ path: 'reading.md', title: 'Reading' })
  })

  it('invites a first page when the vault is empty', () => {
    render({ notes: { status: 'ready', items: [] } })
    expect(container.textContent).toContain('No pages yet')
  })

  it('turns off every change in a read-only vault, saying why', () => {
    const onBin = vi.fn()
    const onMove = vi.fn()
    render({ readOnly: true, onBin, onMove })
    for (const name of ['+ New page', 'Bin']) {
      const off = button(name)
      expect(off.getAttribute('aria-disabled')).toBe('true')
      expect(off.title).toContain('open read-only')
      act(() => off.click())
    }
    expect(onCreate).not.toHaveBeenCalled()
    expect(onBin).not.toHaveBeenCalled()
    expect(button('Add a page inside Reading')).toBeUndefined()
    expect(button('Options for Reading')).toBeDefined()
    expect(row('Reading').getAttribute('draggable')).toBeNull()
    drag('dragstart', row('Reading'))
    expect(drag('dragover', row('Cortex')).defaultPrevented).toBe(false)
    drag('drop', row('Cortex'))
    expect(onMove).not.toHaveBeenCalled()
  })
})

// jsdom has no DragEvent, so drags are plain events carrying a fake dataTransfer.
function drag(type, element) {
  const event = new Event(type, { bubbles: true, cancelable: true })
  event.dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  act(() => element.dispatchEvent(event))
  return event
}
const row = (title) => button(title).parentElement
const typeSearch = (text) => {
  const search = container.querySelector('input[type="search"]')
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(search, text)
    search.dispatchEvent(new Event('input', { bubbles: true }))
  })
}
const tree = () => container.querySelector('nav ul').parentElement

describe('Sidebar page drags', () => {
  let onMove
  beforeEach(() => {
    onMove = vi.fn()
  })

  it('puts a page dropped on another page inside it, and unfolds that page', () => {
    render({ onMove })
    drag('dragstart', button('Reading'))
    expect(row('Reading').className).toContain('opacity-40')
    expect(drag('dragover', row('Cortex')).defaultPrevented).toBe(true)
    expect(row('Cortex').className).toContain('ring-indigo-300')
    drag('drop', row('Cortex'))
    expect(onMove).toHaveBeenCalledWith('reading.md', 'cortex.md')
    expect(reachable()).toContain('Sync')
    expect(row('Reading').className).not.toContain('opacity-40')
  })

  it('never offers a page itself, its sub-pages, or where it already is', () => {
    render({ onMove, activePath: 'cortex/sync.md' })
    drag('dragstart', button('Cortex'))
    expect(drag('dragover', row('Cortex')).defaultPrevented).toBe(false)
    expect(drag('dragover', row('Sync')).defaultPrevented).toBe(false)
    // Already at the top level.
    expect(drag('dragover', tree()).defaultPrevented).toBe(false)
    drag('drop', row('Sync'))
    expect(onMove).not.toHaveBeenCalled()

    drag('dragstart', button('Sync'))
    expect(drag('dragover', row('Cortex')).defaultPrevented).toBe(false)
  })

  it('moves a sub-page to the top level when dropped below the tree', () => {
    render({ onMove, activePath: 'cortex/sync.md' })
    drag('dragstart', button('Sync'))
    expect(drag('dragover', tree()).defaultPrevented).toBe(true)
    expect(tree().className).toContain('outline-indigo-300')
    // Over a row that refuses it, the top level no longer shows as the target.
    drag('dragover', row('Sync'))
    expect(tree().className).not.toContain('outline-indigo-300')
    drag('dragover', tree())
    drag('drop', tree())
    expect(onMove).toHaveBeenCalledWith('cortex/sync.md', null)
  })

  it('lifts the whole row, so a drag can start anywhere on it', () => {
    render({ onMove })
    expect(row('Reading').getAttribute('draggable')).toBe('true')
    const start = drag('dragstart', row('Reading'))
    expect(start.dataTransfer.setData).toHaveBeenCalledWith(
      'application/x-cortex-page',
      'reading.md',
    )
    expect(row('Reading').className).toContain('opacity-40')
  })

  it('unfolds a folded page held under a drag, so the page can go deeper', () => {
    vi.useFakeTimers()
    try {
      render({ onMove })
      drag('dragstart', button('Reading'))
      drag('dragover', row('Cortex'))
      act(() => vi.advanceTimersByTime(300))
      expect(reachable()).not.toContain('Sync')
      act(() => vi.advanceTimersByTime(300))
      expect(reachable()).toContain('Sync')
      drag('drop', row('Sync'))
      expect(onMove).toHaveBeenCalledWith('reading.md', 'cortex/sync.md')
    } finally {
      vi.useRealTimers()
    }
  })

  it('unfolds a folder with no page of its own under a drag too', () => {
    vi.useFakeTimers()
    try {
      const items = [...ITEMS, { path: 'archive/old.md', title: 'Old' }]
      render({ onMove, notes: { status: 'ready', items } })
      drag('dragstart', button('Reading'))
      const folder = button('archive').parentElement
      // A folder is no place to drop, but holding over it still opens it.
      expect(drag('dragover', folder).defaultPrevented).toBe(false)
      act(() => vi.advanceTimersByTime(600))
      expect(reachable()).toContain('Old')
      drag('dragover', row('Old'))
      drag('drop', row('Old'))
      expect(onMove).toHaveBeenCalledWith('reading.md', 'archive/old.md')
    } finally {
      vi.useRealTimers()
    }
  })

  it('leaves a page folded when the drag moves on before the delay', () => {
    vi.useFakeTimers()
    try {
      render({ onMove })
      drag('dragstart', button('Reading'))
      drag('dragover', row('Cortex'))
      act(() => vi.advanceTimersByTime(300))
      drag('dragover', tree())
      act(() => vi.advanceTimersByTime(600))
      expect(reachable()).not.toContain('Sync')
    } finally {
      vi.useRealTimers()
    }
  })

  it('ignores drags that are not sidebar pages, like files', () => {
    render({ onMove })
    expect(drag('dragover', row('Cortex')).defaultPrevented).toBe(false)
    drag('drop', row('Cortex'))
    expect(onMove).not.toHaveBeenCalled()
  })
})

describe('Sidebar with a Server side', () => {
  const BOTH = [
    ...ITEMS,
    { path: 'server:plan.md', title: 'Plan' },
    { path: 'server:plan/step.md', title: 'Step' },
  ]
  const both = (props) =>
    render({ serverActive: true, notes: { status: 'ready', items: BOTH }, ...props })
  const section = (side) => container.querySelector(`section[data-side="${side}"]`)
  const heading = (side) => container.querySelector(`#sidebar-side-${side}`)
  beforeEach(() => localStorage.clear())

  it('shows Server above Local, each with its own pages', () => {
    both()
    const headings = [...container.querySelectorAll('h2')].map((each) => each.textContent)
    expect(headings.map((each) => each.replace('▶', ''))).toEqual(['Server', 'Local'])
    expect(section('server').textContent).toContain('Plan')
    expect(section('server').textContent).not.toContain('Reading')
    expect(section('local').textContent).toContain('Reading')
    expect(section('local').textContent).not.toContain('Plan')
    expect(reachable()).toEqual(['Plan', 'Cortex', 'Reading'])
  })

  it('marks the Server heading alone with what sync is doing, apart from its button', async () => {
    serverStatus.mockResolvedValueOnce({ reach: 'online', state: 'syncing', lastSynced: null })
    both()
    await act(async () => {})
    const mark = section('server').querySelector('h2 [role="img"]')
    expect(mark.getAttribute('aria-label')).toBe('Syncing…')
    // The heading's button keeps its plain name.
    expect(heading('server').textContent.replace('▶', '')).toBe('Server')
    expect(section('local').querySelector('[role="img"]')).toBeNull()
  })

  it('shows one plain tree with no server', () => {
    render({ notes: { status: 'ready', items: ITEMS } })
    expect(container.querySelector('section[data-side]')).toBeNull()
    expect(button('Bin')).toBeDefined()
  })

  it('folds a side away from its heading, out of the tab order', () => {
    both()
    const server = heading('server')
    expect(server.getAttribute('aria-expanded')).toBe('true')
    act(() => server.click())
    expect(server.getAttribute('aria-expanded')).toBe('false')
    expect(reachable()).toEqual(['Cortex', 'Reading'])
    // The fold is kept on the device.
    act(() => root.unmount())
    root = createRoot(container)
    both()
    expect(heading('server').getAttribute('aria-expanded')).toBe('false')
    act(() => heading('server').click())
    expect(reachable()).toEqual(['Plan', 'Cortex', 'Reading'])
  })

  it('unfolds a folded side when one of its pages opens', () => {
    both()
    act(() => heading('server').click())
    both({ activePath: 'server:plan/step.md' })
    expect(heading('server').getAttribute('aria-expanded')).toBe('true')
    expect(reachable()).toContain('Step')
  })

  it('makes a page and opens the Bin on each side', () => {
    const onBin = vi.fn()
    both({ onBin })
    act(() => button('New page on Server').click())
    expect(onCreate).toHaveBeenLastCalledWith(undefined, 'server')
    act(() => button('New page on Local').click())
    expect(onCreate).toHaveBeenLastCalledWith(undefined, 'local')
    const bin = button('Server Bin')
    act(() => bin.click())
    expect(onBin).toHaveBeenCalledWith(bin, 'server')
    expect(button('Bin')).toBeUndefined()
  })

  it('moves a page across sides: into a page there, or onto its heading', () => {
    const onMove = vi.fn()
    both({ onMove })
    drag('dragstart', button('Reading'))
    expect(drag('dragover', row('Plan')).defaultPrevented).toBe(true)
    drag('drop', row('Plan'))
    expect(onMove).toHaveBeenLastCalledWith('reading.md', 'server:plan.md', 'server')

    drag('dragstart', button('Reading'))
    // Its own side's top level is where it is already.
    expect(drag('dragover', section('local')).defaultPrevented).toBe(false)
    expect(drag('dragover', heading('server')).defaultPrevented).toBe(true)
    expect(section('server').className).toContain('outline-indigo-300')
    expect(section('local').className).not.toContain('outline-indigo-300')
    drag('drop', heading('server'))
    expect(onMove).toHaveBeenLastCalledWith('reading.md', null, 'server')
  })

  describe('with spaces', () => {
    const TEAM = { slug: 'team', name: 'Team', role: 'owner', archived: false, members: 2 }
    const DOCS = { slug: 'docs', name: 'Docs', role: 'viewer', archived: false, members: 3 }
    const SPACE_ITEMS = [
      ...BOTH,
      { path: 'space:team:goals.md', title: 'Goals' },
      { path: 'space:docs:guide.md', title: 'Guide' },
    ]
    const spaced = (props) =>
      both({ notes: { status: 'ready', items: SPACE_ITEMS }, spaces: [TEAM, DOCS], ...props })

    it('shows each space’s pages in a Spaces group, with its role', () => {
      spaced()
      const headings = [...container.querySelectorAll('h2')].map((each) =>
        each.textContent.replace('▶', ''),
      )
      expect(headings[0]).toBe('Server')
      expect(headings).toContain('Spaces')
      expect(headings.at(-1)).toBe('Local')
      expect(section('space:team').textContent).toContain('Goals')
      expect(section('space:team').textContent).not.toContain('Guide')
      expect(section('space:docs').textContent).toContain('Viewer')
    })

    it('opens a space’s ⋯ menu and makes a page in it', () => {
      const onSpaceMenu = vi.fn()
      spaced({ onSpaceMenu })
      const options = button('Options for the space Team')
      act(() => options.click())
      expect(onSpaceMenu).toHaveBeenCalledWith('team', options)
      act(() => button('New page on Team').click())
      expect(onCreate).toHaveBeenLastCalledWith(undefined, 'space:team')
    })

    it('turns off changes in a space its user only views, saying why', () => {
      spaced()
      const make = button('New page on Docs')
      expect(make.disabled || make.getAttribute('aria-disabled') === 'true').toBe(true)
      expect(make.title).toContain('You’re a viewer in “Docs”')
    })

    it('offers New space only when it is given, with a line when there are none', () => {
      const onNewSpace = vi.fn()
      both({ spaces: [], onNewSpace })
      expect(container.textContent).toContain('Spaces hold pages you work on with others.')
      // Its + is hidden from screen readers.
      act(() => button('+New space').click())
      expect(onNewSpace).toHaveBeenCalled()
      both({ spaces: [] })
      expect(button('+New space')).toBeUndefined()
    })

    it('marks a page someone else is editing', () => {
      const presence = new Map([['space:team:goals.md', [{ user: 'bob', name: 'Bob' }]]])
      spaced({ presence })
      expect(section('space:team').textContent).toContain('Bob is editing')
    })
  })

  it('says which side each search result is on', async () => {
    vi.useFakeTimers()
    try {
      searchNotes.mockResolvedValue([
        { path: 'server:plan.md', title: 'Plan', snippet: 'the plan', attachment: null },
        { path: 'reading.md', title: 'Reading', snippet: 'a plan', attachment: null },
      ])
      both()
      typeSearch('plan')
      await act(() => vi.advanceTimersByTimeAsync(200))
      const results = container.querySelector('[aria-label="Search results"]')
      expect([...results.querySelectorAll('li')].map((each) => each.textContent)).toEqual([
        'PlanServer · the plan',
        'ReadingLocal · a plan',
      ])
    } finally {
      vi.useRealTimers()
    }
  })
})

describe('Sidebar motion', () => {
  const proto = HTMLElement.prototype
  const { animate, getBoundingClientRect, getClientRects } = proto

  // Each element shows 10 px tall below the one before it in the page, so order is place,
  // in a box showing all of them.
  beforeEach(() => {
    window.matchMedia = vi.fn(() => ({ matches: false }))
    proto.animate = vi.fn(() => ({ cancel() {} }))
    proto.getBoundingClientRect = function () {
      const top = [...document.querySelectorAll('*')].indexOf(this) * 10
      return { top, left: 0, height: 10 }
    }
    proto.getClientRects = function () {
      return [this.getBoundingClientRect()]
    }
    Object.defineProperty(proto, 'clientHeight', { configurable: true, get: () => 10000 })
  })

  afterEach(() => {
    proto.animate = animate
    proto.getBoundingClientRect = getBoundingClientRect
    proto.getClientRects = getClientRects
    delete proto.clientHeight
  })

  const slid = () => proto.animate.mock.contexts.map((element) => element.dataset.flip).sort()
  const listed = (items) => ({ notes: { status: 'ready', items } })

  it('slides rows a rename reorders, never on the first showing', () => {
    render()
    expect(slid()).toEqual([])
    render(
      listed(ITEMS.map((item) => (item.path === 'reading.md' ? { ...item, title: 'A' } : item))),
    )
    expect(slid()).toEqual(['cortex.md', 'reading.md'])
  })

  it('slides a moved page from its old place', () => {
    render({ activePath: 'cortex/sync.md' })
    const moves = [{ from: 'reading.md', to: 'cortex/reading.md' }]
    const items = ITEMS.map((item) =>
      item.path === 'reading.md' ? { ...item, path: 'cortex/reading.md' } : item,
    )
    render({ activePath: 'cortex/sync.md', moves, ...listed(items) })
    expect(slid()).toContain('cortex/reading.md')
  })

  it('slides nothing when a move unfolds the page it went into', () => {
    // Cortex is folded; moving the open page into it unfolds it, showing Sync.
    render({ activePath: 'reading.md' })
    const moves = [{ from: 'reading.md', to: 'cortex/reading.md' }]
    const items = ITEMS.map((item) =>
      item.path === 'reading.md' ? { ...item, path: 'cortex/reading.md' } : item,
    )
    render({ activePath: 'cortex/reading.md', moves, ...listed(items) })
    expect(reachable()).toContain('Sync')
    expect(slid()).toEqual([])
  })

  it('leaves rows in folded pages and unchanged lists alone', () => {
    render()
    render({ menuPath: 'reading.md' })
    act(() => button('Show pages inside Cortex').click())
    expect(slid()).toEqual([])
    // A new page on top pushes every row down; Merge, folded inside Sync, is out of sight.
    render(listed([{ path: 'a.md', title: 'A' }, ...ITEMS]))
    expect(slid()).not.toContain('cortex/sync/merge.md')
    expect(slid()).toContain('cortex/sync.md')
  })

  // Rows faded in, by key; slides move by transform.
  const faded = () =>
    proto.animate.mock.contexts
      .filter((_, index) => proto.animate.mock.calls[index][0][0].opacity === 0)
      .map((element) => element.dataset.flip)
      .sort()

  it('slides a folder with no page of its own when a move renames it', () => {
    // Drafts is a folder inside Cortex; Cortex moves inside Reading, taking it along.
    const idea = { path: 'cortex/drafts/idea.md', title: 'Idea' }
    render({ activePath: idea.path, ...listed([...ITEMS, idea]) })
    const into = (path) => (path === 'reading.md' ? path : `reading/${path}`)
    const moved = [...ITEMS, idea].filter((item) => item.path !== 'reading.md')
    const moves = moved.map((item) => ({ from: item.path, to: into(item.path) }))
    const items = [...ITEMS, idea].map((item) => ({ ...item, path: into(item.path) }))
    render({ activePath: into(idea.path), moves, ...listed(items) })
    expect(slid()).toContain('reading/cortex/drafts')
    expect(faded()).toEqual([])
  })

  it('fades in a new page and a new pin, not sliding them', () => {
    render()
    const pin = { path: 'reading.md', title: 'Reading' }
    render({ pinned: [pin], ...listed([...ITEMS, { path: 'z.md', title: 'Z' }]) })
    expect(faded()).toEqual(['pinned:reading.md', 'z.md'])
    // Its fade is its only animation.
    expect(slid().filter((key) => key === 'z.md')).toEqual(['z.md'])
  })

  it('keeps a pinned page that moved, fading nothing', () => {
    const pinned = (path) => [{ path, title: 'Reading' }]
    render({ pinned: pinned('reading.md') })
    const moves = [{ from: 'reading.md', to: 'cortex/reading.md' }]
    const items = ITEMS.map((item) =>
      item.path === 'reading.md' ? { ...item, path: 'cortex/reading.md' } : item,
    )
    render({ pinned: pinned('cortex/reading.md'), moves, ...listed(items) })
    expect(faded()).toEqual([])
  })

  it('fades nothing in when a page goes or comes back while its sub-pages stay', () => {
    render({ activePath: 'cortex/sync.md' })
    const folder = listed(ITEMS.filter((item) => item.path !== 'cortex.md'))
    render({ activePath: 'cortex/sync.md', ...folder })
    expect(container.querySelector('[data-flip="cortex"]')).not.toBeNull()
    render({ activePath: 'cortex/sync.md' })
    expect(faded()).toEqual([])
  })

  it('fades nothing in when the list first loads', () => {
    render({ notes: { status: 'loading', items: [] } })
    render()
    expect(slid()).toEqual([])
  })

  it('fades nothing in while searching, nor when the search clears', () => {
    render()
    const search = container.querySelector('input[type="search"]')
    const typeIn = (text) =>
      act(() => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(search, text)
        search.dispatchEvent(new Event('input', { bubbles: true }))
      })
    typeIn('z')
    render(listed([...ITEMS, { path: 'z.md', title: 'Z' }]))
    typeIn('')
    expect(slid()).toEqual([])
  })
})
