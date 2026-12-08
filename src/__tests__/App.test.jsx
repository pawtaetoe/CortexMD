// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { App } from '../App.jsx'
import { toggleFold } from '../editor/extensions/headingFolds.js'
import { COMPACT_QUERY } from '../ui/compact.js'
import {
  capture,
  compareNotes,
  createNote,
  folderView,
  keepTheirs,
  linkedFrom,
  listNotes,
  movePage,
  newFromTemplate,
  openToday,
  readNote,
  saveNote,
} from '../vault/vault.js'

vi.mock('../vault/vault.js', async (importOriginal) => ({
  ...(await importOriginal()),
  binPage: vi.fn(async () => {}),
  capture: vi.fn(),
  compareNotes: vi.fn(async () => [[{ kind: 'added', text: 'Mine' }]]),
  createNote: vi.fn(),
  folderView: vi.fn(async () => ({ notes: [], more: false })),
  keepTheirs: vi.fn(async () => {}),
  newFromTemplate: vi.fn(),
  openToday: vi.fn(),
  linkedFrom: vi.fn(async () => []),
  listNotes: vi.fn(),
  movePage: vi.fn(),
  onVaultChanged: vi.fn(async () => () => {}),
  pageInfo: vi.fn(async () => ({ modified: 0, words: 2 })),
  readNote: vi.fn(async () => ({ body: '## Plan\n\nText\n', properties: {}, rev: 'r1' })),
  saveNote: vi.fn(),
}))

vi.mock('../server/account.js', async (importOriginal) => ({
  ...(await importOriginal()),
  onJoinLink: vi.fn(async () => () => {}),
  takeJoinLink: vi.fn(async () => null),
}))

vi.mock('../github/github.js', async (importOriginal) => ({
  ...(await importOriginal()),
  githubInfo: vi.fn(async () => ({ token: 'none', repos: [], agentRepos: [] })),
  githubStatus: vi.fn(async () => null),
  onGitHubChanged: vi.fn(async () => () => {}),
  onGitHubStatus: vi.fn(async () => () => {}),
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// jsdom has no layout; focusing the text scrolls the caret into view.
const LINE = { left: 0, top: 0, right: 0, bottom: 16, width: 0, height: 16, x: 0, y: 0 }
Element.prototype.scrollIntoView = () => {}
Range.prototype.getClientRects = () => [LINE]
Range.prototype.getBoundingClientRect = () => LINE

const VAULT = '/home/me/Notes'
const BEFORE = [
  { path: 'a.md', title: 'A' },
  { path: 'x.md', title: 'X' },
]
const AFTER = [
  { path: 'x.md', title: 'X' },
  { path: 'x/a.md', title: 'A' },
]
const FOLD = '2:0:Plan'

let root, container

const stored = (kind) => JSON.parse(localStorage.getItem(`cortexmd.${kind}:${VAULT}`))
const settle = () => act(() => vi.advanceTimersByTimeAsync(0))

// Opens `a.md` with its `## Plan` heading folded, the change still waiting out its pause.
async function openWithPendingFold() {
  const note = { body: '## Plan\n\nText\n', properties: {}, rev: 'r1' }
  const initial = { items: BEFORE, last: { entry: BEFORE[0], note } }
  await act(async () =>
    root.render(<App vault={{ root: VAULT, name: 'Notes' }} initial={initial} />),
  )
  act(() => toggleFold(container.querySelector('.note-content').editor.view, 0))
  expect(stored('folds')).toEqual({})
}

// Runs `label` in the open page's ⋯ menu.
async function runPageAction(label) {
  act(() => container.querySelector('button[aria-label="Page options"]').click())
  await settle()
  const item = [...document.querySelectorAll('[data-item]')].find(
    (element) => element.textContent === label,
  )
  act(() => item.click())
  await settle()
}

// Moves the open page inside X through "Move to…".
async function moveInsideX() {
  await runPageAction('Move to…')
  const option = [...document.querySelectorAll('[role="option"]')].find((element) =>
    element.textContent.startsWith('X'),
  )
  act(() => option.click())
  await settle()
}

beforeEach(() => {
  // Only timeouts: the fold pause must not run out before the move.
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  localStorage.clear()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  listNotes.mockResolvedValue(BEFORE)
  movePage.mockResolvedValue({ moves: [{ from: 'a.md', to: 'x/a.md' }], notice: null })
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.clearAllMocks()
  vi.useRealTimers()
})

describe('App, page stores across moves and the Bin', () => {
  it('takes a fold change still waiting along with an in-app move', async () => {
    await openWithPendingFold()
    listNotes.mockResolvedValue(AFTER)
    await moveInsideX()
    expect(movePage).toHaveBeenCalledOnce()
    expect(container.querySelector('.note-content')).not.toBeNull()
    expect(stored('folds')).toEqual({ 'x/a.md': [FOLD] })
  })

  it('moves the pin, recent, font and folds even when listing fails after the move', async () => {
    localStorage.setItem(`cortexmd.pins:${VAULT}`, JSON.stringify(['a.md']))
    localStorage.setItem(`cortexmd.recent:${VAULT}`, JSON.stringify(['x.md', 'a.md']))
    localStorage.setItem(`cortexmd.pageFonts:${VAULT}`, JSON.stringify({ 'a.md': { size: 'l' } }))
    await openWithPendingFold()
    // The picker's list, then the list after the move.
    listNotes.mockResolvedValueOnce(BEFORE).mockRejectedValueOnce(new Error('Disk gone'))
    await moveInsideX()
    expect(stored('pins')).toEqual(['x/a.md'])
    expect(stored('recent')).toEqual(['x.md', 'x/a.md'])
    expect(stored('pageFonts')).toEqual({ 'x/a.md': { size: 'l' } })
    expect(stored('folds')).toEqual({ 'x/a.md': [FOLD] })
  })

  it('drops a fold change still waiting when the page goes to the Bin', async () => {
    await openWithPendingFold()
    // Listing fails after, so no pruning by the list hides a fold left behind.
    listNotes.mockRejectedValue(new Error('Disk gone'))
    await runPageAction('Move to Bin')
    expect(container.querySelector('.note-content')).toBeNull()
    await act(() => vi.advanceTimersByTimeAsync(1000))
    expect(stored('folds')).toEqual({})
  })
})

describe('App, New page', () => {
  it('opens the new page with its title to type in', async () => {
    const page = { path: 'Untitled.md', title: 'Untitled' }
    createNote.mockResolvedValue(page)
    readNote.mockResolvedValueOnce({ body: '', properties: { title: 'Untitled' }, rev: 'r1' })
    await act(async () =>
      root.render(
        <App vault={{ root: VAULT, name: 'Notes' }} initial={{ items: BEFORE, last: null }} />,
      ),
    )
    listNotes.mockResolvedValue([...BEFORE, page])
    const button = [...container.querySelectorAll('nav button')].find(
      (each) => each.textContent === '+ New page',
    )
    await act(async () => button.click())
    await settle()
    // A string's own `link` method once passed for a jump to a link and broke the page.
    const title = container.querySelector('input[aria-label="Title"]')
    expect(title.value).toBe('Untitled')
    expect(document.activeElement).toBe(title)
    // Selected whole, so the name typed replaces "Untitled" instead of following it.
    expect([title.selectionStart, title.selectionEnd]).toEqual([0, 'Untitled'.length])
  })
})

describe('App, Today and templates from the palette', () => {
  const TEMPLATE = { path: 'templates/meeting.md', title: 'Meeting' }
  const render = (items) =>
    act(async () =>
      root.render(<App vault={{ root: VAULT, name: 'Notes' }} initial={{ items, last: null }} />),
    )
  // Opens the palette with Ctrl+K and runs the command titled `title`.
  async function runCommand(title) {
    act(() =>
      window.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'k', code: 'KeyK', ctrlKey: true, bubbles: true }),
      ),
    )
    await settle()
    const option = [...document.querySelectorAll('[role="option"]')].find((element) =>
      element.textContent.startsWith(title),
    )
    await act(async () => option.click())
    await settle()
  }

  it('opens Today’s page, the cursor in its text', async () => {
    const today = { path: 'inbox/2026-12-08.md', title: '2026-12-08' }
    openToday.mockResolvedValue(today.path)
    await render(BEFORE)
    listNotes.mockResolvedValue([...BEFORE, today])
    await runCommand('Open Today')
    expect(openToday).toHaveBeenCalledOnce()
    expect(readNote).toHaveBeenLastCalledWith(today.path)
    expect(container.querySelector('.note-content')).not.toBeNull()
  })

  it('says Today couldn’t open, and why', async () => {
    openToday.mockRejectedValue(new Error('The server is unreachable.'))
    await render(BEFORE)
    await runCommand('Open Today')
    expect(container.querySelector('[role="alert"]').textContent).toContain(
      'Couldn’t open Today. The server is unreachable.',
    )
  })

  it('names a page from a template, then opens it', async () => {
    const made = { path: 'sync.md', title: 'Sync' }
    newFromTemplate.mockResolvedValue(made)
    await render([...BEFORE, TEMPLATE])
    listNotes.mockResolvedValue([...BEFORE, TEMPLATE, made])
    await runCommand('New from template: Meeting')
    const field = document.querySelector('input[aria-label="Page title"]')
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(field, 'Sync')
      field.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () => field.form.requestSubmit())
    await settle()
    expect(newFromTemplate).toHaveBeenCalledWith('templates/meeting.md', 'Sync')
    expect(document.querySelector('input[aria-label="Page title"]')).toBeNull()
    expect(readNote).toHaveBeenLastCalledWith('sync.md')
  })
})

describe('App, a page’s Table and Kanban', () => {
  const ITEMS = [
    { path: 'board.md', title: 'Board' },
    { path: 'board/ship.md', title: 'Ship' },
  ]
  const render = () =>
    act(async () =>
      root.render(
        <App
          vault={{ root: VAULT, name: 'Notes' }}
          initial={{
            items: ITEMS,
            last: { entry: ITEMS[0], note: { body: 'Text\n', properties: {}, rev: 'r1' } },
          }}
        />,
      ),
    )
  const choice = (label) =>
    [...container.querySelectorAll('[role="radio"]')].find((each) => each.textContent === label)

  beforeEach(() => {
    listNotes.mockResolvedValue(ITEMS)
    folderView.mockResolvedValue({
      notes: [{ ...ITEMS[1], icon: null, rev: 'r1', properties: { status: 'active' } }],
      more: false,
    })
  })

  it('switches a page with sub-pages to its Table, remembered on this device', async () => {
    await render()
    expect(choice('Document').getAttribute('aria-checked')).toBe('true')
    await act(async () => choice('Table').click())
    await settle()
    expect(folderView).toHaveBeenCalledWith('board.md')
    expect(container.querySelector('table')).not.toBeNull()
    expect(container.querySelector('.note-content')).toBeNull()
    expect(stored('views')).toEqual({ 'board.md': 'table' })

    await act(async () => choice('Kanban').click())
    await settle()
    expect(container.querySelector('section h2').textContent).toContain('Active')
    expect(stored('views')).toEqual({ 'board.md': 'kanban' })
  })

  it('reads the document again on the way back, and forgets the choice', async () => {
    localStorage.setItem(`cortexmd.views:${VAULT}`, JSON.stringify({ 'board.md': 'table' }))
    await render()
    expect(container.querySelector('table')).not.toBeNull()
    readNote.mockClear()
    await act(async () => choice('Document').click())
    await settle()
    expect(readNote).toHaveBeenCalledWith('board.md')
    expect(container.querySelector('.note-content')).not.toBeNull()
    expect(stored('views')).toEqual({})
  })

  it('offers no views on a page without sub-pages', async () => {
    listNotes.mockResolvedValue(BEFORE)
    await act(async () =>
      root.render(
        <App
          vault={{ root: VAULT, name: 'Notes' }}
          initial={{
            items: BEFORE,
            last: { entry: BEFORE[0], note: { body: 'Text\n', properties: {}, rev: 'r1' } },
          }}
        />,
      ),
    )
    expect(choice('Table')).toBeUndefined()
  })
})

describe('App, a Linked from entry', () => {
  afterEach(() => linkedFrom.mockResolvedValue([]))

  it('opens the linking page with the cursor at its link', async () => {
    const note = (body) => ({ body, properties: {}, rev: 'r1' })
    readNote.mockResolvedValueOnce(note('Intro\n\nSee [[A]]\n'))
    linkedFrom.mockResolvedValue([{ path: 'x.md', title: 'X', snippet: 'See [[A]]' }])
    const initial = { items: BEFORE, last: { entry: BEFORE[0], note: note('A\n') } }
    await act(async () =>
      root.render(<App vault={{ root: VAULT, name: 'Notes' }} initial={initial} />),
    )
    const entry = container.querySelector('section[aria-label="Linked from"] li button')
    await act(async () => entry.click())
    await settle()
    const { editor } = container.querySelector('.note-content')
    expect(editor.getText()).toContain('Intro')
    // "Intro" fills 0–7; "See " runs 8–12.
    expect(editor.state.selection.from).toBe(12)
    expect(container.querySelectorAll('.link-flash')).toHaveLength(1)
  })

  it('opens it with a crossfade, never morphing its sidebar row into the title', async () => {
    const note = (body) => ({ body, properties: {}, rev: 'r1' })
    readNote.mockResolvedValueOnce(note('See [[A]]\n'))
    linkedFrom.mockResolvedValue([{ path: 'x.md', title: 'X', snippet: 'See [[A]]' }])
    const initial = { items: BEFORE, last: { entry: BEFORE[0], note: note('A\n') } }
    await act(async () =>
      root.render(<App vault={{ root: VAULT, name: 'Notes' }} initial={initial} />),
    )
    expect(container.querySelector('[data-note-link="x.md"]')).not.toBeNull()
    const morphed = []
    document.startViewTransition = (update) => {
      update()
      morphed.push(document.documentElement.classList.contains('morph-to-title'))
      return { finished: Promise.resolve() }
    }
    window.matchMedia = () => ({ matches: false })
    try {
      const entry = container.querySelector('section[aria-label="Linked from"] li button')
      await act(async () => entry.click())
      await settle()
    } finally {
      delete document.startViewTransition
      delete window.matchMedia
    }
    expect(morphed).toEqual([false])
  })
})

describe('App, a conflict copy found later', () => {
  const COPY = 'a.conflict-other.md'
  const ITEMS = [...BEFORE, { path: COPY, title: 'A', conflict: { original: 'a.md' } }]
  const note = (body, rev) => ({ frontmatter: '', body, review: '', properties: {}, rev })
  const dialog = () => document.querySelector('[role="dialog"][aria-labelledby="compare-heading"]')
  const button = (label) =>
    [...container.querySelectorAll('button')].find((each) => each.textContent === label)

  // Opens the copy, its page `a.md` holding `Theirs`.
  async function openCopy() {
    listNotes.mockResolvedValue(ITEMS)
    readNote.mockImplementation(async (path) =>
      path === COPY ? note('Mine\n', 'c1') : note('Theirs\n', 'r1'),
    )
    const initial = { items: ITEMS, last: { entry: ITEMS[2], note: note('Mine\n', 'c1') } }
    await act(async () =>
      root.render(<App vault={{ root: VAULT, name: 'Notes' }} initial={initial} />),
    )
  }

  afterEach(() =>
    readNote.mockImplementation(async () => ({
      body: '## Plan\n\nText\n',
      properties: {},
      rev: 'r1',
    })),
  )

  it('opens its page with Compare from the ⋯ menu, and Keep theirs bins the copy', async () => {
    await openCopy()
    await runPageAction('Compare with original…')
    expect(container.querySelector('.note-content').editor.getText()).toBe('Theirs')
    expect(compareNotes).toHaveBeenCalledExactlyOnceWith('a.md', COPY)
    expect(dialog().textContent).toContain('Yours: Mine')
    listNotes.mockResolvedValue(BEFORE)
    act(() =>
      [...dialog().querySelectorAll('button')].find((b) => b.textContent === 'Keep theirs').click(),
    )
    await settle()
    expect(keepTheirs).toHaveBeenCalledExactlyOnceWith(
      'a.md',
      note('Theirs\n', 'r1'),
      COPY,
      note('Mine\n', 'c1'),
    )
    expect(dialog()).toBeNull()
    expect(container.querySelector(`[data-note-link="${COPY}"]`)).toBeNull()
  })

  it('saves what was typed in the copy before comparing from its notice', async () => {
    saveNote.mockResolvedValue({ status: 'saved', note: note('Mine typed\n', 'c2'), merged: false })
    await openCopy()
    expect(button('Compare')).toBeDefined()
    act(() => container.querySelector('.note-content').editor.commands.insertContent(' typed'))
    await act(async () => button('Compare').click())
    await settle()
    expect(saveNote).toHaveBeenCalledOnce()
    expect(saveNote.mock.calls[0][0]).toBe(COPY)
    expect(saveNote.mock.invocationCallOrder[0]).toBeLessThan(
      compareNotes.mock.invocationCallOrder[0],
    )
    expect(dialog()).not.toBeNull()
  })

  it('keeps the copy open when what was typed in it could not be saved', async () => {
    saveNote
      .mockResolvedValue({ status: 'saved', note: note('Mine typed\n', 'c2'), merged: false })
      .mockRejectedValueOnce(new Error('Disk full'))
    await openCopy()
    act(() => container.querySelector('.note-content').editor.commands.insertContent(' typed'))
    await act(async () => button('Compare').click())
    await settle()
    expect(saveNote.mock.calls[0][0]).toBe(COPY)
    expect(compareNotes).not.toHaveBeenCalled()
    expect(dialog()).toBeNull()
    expect(container.querySelector('.note-content').editor.getText()).toContain('typed')
    expect(container.textContent).toContain(
      'Couldn’t save “A”, so it stays open. Your edits are still here.',
    )
  })
})

describe('App, pages renamed on opening the vault', () => {
  const render = (vault, initial = { items: BEFORE, last: null }) =>
    act(async () => root.render(<App vault={vault} initial={initial} />))
  const labels = ['Renamed pages', 'Pages left out', 'Renamed and left-out pages']
  const notice = () =>
    container.querySelector(labels.map((label) => `section[aria-label="${label}"]`).join()) ??
    undefined
  const news = () => container.querySelector('p[role="status"]').textContent
  const page = (from, to) => ({ from, to, linksUpdated: true })

  it('lists the renames, the first five and how many more, until dismissed', async () => {
    const renamed = Array.from({ length: 7 }, (_, i) => page(`n:${i}.md`, `n-${i}.md`))
    await render({ root: VAULT, name: 'Notes', renamed })
    expect(notice().textContent).toContain('7 pages were renamed')
    expect(notice().textContent).toContain('Links to them were updated.')
    expect(news()).toContain('7 pages were renamed')
    const items = [...notice().querySelectorAll('li')].map((item) => item.textContent)
    expect(items).toEqual([
      'n:0 →is now n-0',
      'n:1 →is now n-1',
      'n:2 →is now n-2',
      'n:3 →is now n-3',
      'n:4 →is now n-4',
      'and 2 more',
    ])
    const dismiss = notice().querySelector('button')
    dismiss.focus()
    act(() => dismiss.click())
    expect(notice()).toBeUndefined()
    expect(document.activeElement).toBe(container.querySelector('nav button'))
  })

  it('says one page was renamed, and nothing when none were', async () => {
    await render({ root: VAULT, name: 'Notes', renamed: [page('a:b.md', 'a-b.md')] })
    expect(notice().getAttribute('aria-label')).toBe('Renamed pages')
    expect(notice().textContent).toContain('A page was renamed')
    await render({ root: VAULT, name: 'Notes', renamed: [] })
    expect(notice()).toBeUndefined()
  })

  it('lists pages left out as too deep to rename, alone or after the renames', async () => {
    await render({ root: VAULT, name: 'Notes', renamed: [], tooLong: ['a/b/deep.md'] })
    expect(notice().getAttribute('aria-label')).toBe('Pages left out')
    expect(notice().textContent).toContain(
      'A page is left out because the folders above it have names too long',
    )
    expect(notice().textContent).not.toContain('renamed because')
    expect(news()).toContain('A page is left out')
    expect([...notice().querySelectorAll('li')].map((item) => item.textContent)).toEqual([
      'a/b/deep',
    ])
    const tooLong = Array.from({ length: 6 }, (_, i) => `a/${i}.md`)
    await render({ root: VAULT, name: 'Notes', renamed: [page('a:b.md', 'a-b.md')], tooLong })
    expect(notice().getAttribute('aria-label')).toBe('Renamed and left-out pages')
    expect(notice().textContent).toContain('A page was renamed')
    expect(notice().textContent).toContain('6 pages are left out')
    expect(notice().textContent).toContain('bring them in.')
    const items = [...notice().querySelectorAll('li')].map((item) => item.textContent)
    expect(items).toEqual(['a:b →is now a-b', 'a/0', 'a/1', 'a/2', 'a/3', 'a/4', 'and 1 more'])
    act(() => notice().querySelector('button').click())
    expect(notice()).toBeUndefined()
  })

  it('lists pages that kept their names with why, after those too deep', async () => {
    const kept = [
      { path: 'n:in-use.md', reason: 'inUse' },
      { path: 'locked/n:ro.md', reason: 'noPermission' },
      { path: 'n:full.md', reason: 'noFreeName' },
      { path: 'caf\\xE9', reason: 'failed' },
    ]
    await render({ root: VAULT, name: 'Notes', renamed: [], kept })
    expect(notice().getAttribute('aria-label')).toBe('Pages left out')
    expect(notice().textContent).toContain('4 pages keep names some systems don’t allow')
    expect(news()).toContain('4 pages keep names')
    expect([...notice().querySelectorAll('li')].map((item) => item.textContent)).toEqual([
      'n:in-use: open in another app',
      'locked/n:ro: CortexMD isn’t allowed to change it',
      'n:full: every other name for it is taken',
      'caf\\xE9: renaming it didn’t work',
    ])
    const one = [{ path: 'n:x.md', reason: 'inUse' }]
    await render({ root: VAULT, name: 'Notes', renamed: [], tooLong: ['a/deep.md'], kept: one })
    expect(notice().textContent).toContain('A page keeps a name some systems don’t allow')
    expect(notice().textContent).toContain('A page is left out because the folders')
    expect([...notice().querySelectorAll('li')].map((item) => item.textContent)).toEqual([
      'a/deep',
      'n:x: open in another app',
    ])
    act(() => notice().querySelector('button').click())
    expect(notice()).toBeUndefined()
  })

  it('says when some links still use the old names', async () => {
    const renamed = [page('a:b.md', 'a-b.md'), { ...page('c:d.md', 'c-d.md'), linksUpdated: false }]
    await render({ root: VAULT, name: 'Notes', renamed })
    expect(notice().textContent).toContain('Some links still use the old names')
    expect(notice().textContent).not.toContain('Links to them were updated.')
  })

  it('keeps the pin, recent, font, folds and last note of a page renamed with its sub-page', async () => {
    const after = [
      { path: 'Idea.md', title: 'Upper' },
      { path: 'idea-2.md', title: 'Lower' },
      { path: 'idea-2/child.md', title: 'Child' },
    ]
    localStorage.setItem(`cortexmd.pins:${VAULT}`, JSON.stringify(['idea.md', 'Idea.md']))
    localStorage.setItem(`cortexmd.recent:${VAULT}`, JSON.stringify(['idea.md']))
    localStorage.setItem(
      `cortexmd.pageFonts:${VAULT}`,
      JSON.stringify({ 'idea.md': { size: 'l' } }),
    )
    localStorage.setItem(`cortexmd.folds:${VAULT}`, JSON.stringify({ 'idea/child.md': [FOLD] }))
    localStorage.setItem(`cortexmd.lastNote:${VAULT}`, 'idea/child.md')
    listNotes.mockResolvedValue(after)
    await render({ root: VAULT, name: 'Notes', renamed: [page('idea.md', 'idea-2.md')] }, null)
    await settle()
    expect(stored('pins')).toEqual(['idea-2.md', 'Idea.md'])
    expect(stored('recent')).toEqual(['idea-2.md'])
    expect(stored('pageFonts')).toEqual({ 'idea-2.md': { size: 'l' } })
    expect(stored('folds')).toEqual({ 'idea-2/child.md': [FOLD] })
    expect(localStorage.getItem(`cortexmd.lastNote:${VAULT}`)).toBe('idea-2/child.md')
    expect(container.querySelector('.note-content')).not.toBeNull()
  })

  const IDEA = [{ path: 'idea-2.md', title: 'Idea' }, ...BEFORE]
  it.each([
    ['at launch', null],
    ['after a vault switch', { items: IDEA, last: null }],
  ])('shows the pin of a page renamed on opening with the list, %s', async (_, initial) => {
    const proto = HTMLElement.prototype
    const { animate } = proto
    proto.animate = vi.fn(() => ({ cancel() {} }))
    window.matchMedia = () => ({ matches: false })
    try {
      localStorage.setItem(`cortexmd.pins:${VAULT}`, JSON.stringify(['idea.md']))
      listNotes.mockResolvedValue(IDEA)
      await render({ root: VAULT, name: 'Notes', renamed: [page('idea.md', 'idea-2.md')] }, initial)
      await settle()
      expect(container.querySelector('[data-flip="pinned:idea-2.md"]')).not.toBeNull()
      // Nothing fades in.
      expect(proto.animate).not.toHaveBeenCalled()
    } finally {
      proto.animate = animate
      delete window.matchMedia
    }
  })
})

describe('App, a vault on a network drive', () => {
  const render = (vault) =>
    act(async () => root.render(<App vault={vault} initial={{ items: BEFORE, last: null }} />))
  const notice = () => container.querySelector('section[aria-label="Network drive"]') ?? undefined
  const news = () => container.querySelector('p[role="status"]').textContent
  const NAS = { root: VAULT, name: 'Notes', network: true, renamed: [] }

  it('warns and is read out, until dismissed for that vault for good', async () => {
    await render(NAS)
    expect(notice().textContent).toContain('“Notes” is on a network drive.')
    expect(notice().textContent).toContain('move the folder to a drive in this computer')
    expect(news()).toContain('“Notes” is on a network drive.')
    const dismiss = notice().querySelector('button')
    dismiss.focus()
    act(() => dismiss.click())
    expect(notice()).toBeUndefined()
    expect(document.activeElement).toBe(container.querySelector('nav button'))
    // Opening it again, even after a switch, keeps it dismissed.
    await render({ ...NAS })
    expect(notice()).toBeUndefined()
  })

  it('still warns for another vault on a network drive, and never for a local one', async () => {
    await render(NAS)
    act(() => notice().querySelector('button').click())
    await render({ ...NAS, root: '/mnt/nas/Work', name: 'Work' })
    expect(notice().textContent).toContain('“Work” is on a network drive.')
    await render({ root: '/home/me/Local', name: 'Local', network: false, renamed: [] })
    expect(notice()).toBeUndefined()
  })
})

describe('App, page properties in the ⋯ menu', () => {
  const menuItem = (start) =>
    [...document.querySelectorAll('[data-item]')].find((item) => item.textContent.startsWith(start))

  it('shows type, status and agent access there, and sets status from it', async () => {
    const note = {
      body: 'Text\n',
      properties: { title: 'A', type: 'meeting', status: 'review' },
      rev: 'r1',
    }
    const initial = { items: BEFORE, last: { entry: BEFORE[0], note } }
    await act(async () =>
      root.render(<App vault={{ root: VAULT, name: 'Notes' }} initial={initial} />),
    )
    // None of them under the title.
    expect(container.querySelector('dl')).toBeNull()
    const options = container.querySelector('button[aria-label="Page options"]')
    act(() => options.click())
    await settle()
    expect(menuItem('Status').textContent).toBe('StatusReview')
    expect(menuItem('Agent access').textContent).toBe('Agent accessEmpty')
    expect(document.querySelector('[role="menu"]').textContent).toContain('Type: meeting')

    act(() => menuItem('Status').click())
    await settle()
    const list = document.querySelector('[role="listbox"][aria-label="Status"]')
    expect(document.activeElement).toBe(list)
    const done = [...list.querySelectorAll('[role="option"]')].find(
      (option) => option.textContent === 'Done',
    )
    act(() => done.click())
    await settle()
    // The list closes back to the ⋯ button, and the menu shows the new value.
    expect(document.querySelector('[role="listbox"]')).toBeNull()
    expect(document.activeElement).toBe(options)
    act(() => options.click())
    await settle()
    expect(menuItem('Status').textContent).toBe('StatusDone')
  })
})

describe('App, a vault made by a newer CortexMD', () => {
  async function openIn(vault, body = 'Text\n', properties = { title: 'A' }) {
    const note = { body, properties, rev: 'r1' }
    const initial = { items: BEFORE, last: { entry: BEFORE[0], note } }
    await act(async () => root.render(<App vault={vault} initial={initial} />))
  }

  const buttonNamed = (label) =>
    [...container.querySelectorAll('button')].find((button) =>
      [button.textContent, button.getAttribute('aria-label')].includes(label),
    )

  it('shows the note read-only with a banner that says to update', async () => {
    await openIn({ root: VAULT, name: 'Notes', readOnly: true })
    const banner = [...container.querySelectorAll('[role="status"]')].find((status) =>
      status.textContent.startsWith('Read-only.'),
    )
    expect(banner.textContent).toContain('Update CortexMD to edit them.')
    // Outside the scroller, so the note keeps the pane's full height.
    expect(banner.closest('main')).toBeNull()
    expect(container.querySelector('.note-content').getAttribute('contenteditable')).toBe('false')
    expect(container.querySelector('.note-title').readOnly).toBe(true)
  })

  it('offers nothing in a read-only note that would change it', async () => {
    const body = '> [!TIP] Remember\n> Text\n\n| A | B |\n| - | - |\n| 1 | 2 |\n'
    const properties = { title: 'A', tags: ['plan'], status: 'active', cover: 'c.png' }
    await openIn({ root: VAULT, name: 'Notes', readOnly: true }, body, properties)
    // No block handle or table controls, whose menus edit the note.
    expect(container.querySelector('[data-block-handle]')).toBeNull()
    expect(container.querySelector('.callout-title').readOnly).toBe(true)
    expect(container.querySelector('.callout-kind').disabled).toBe(true)
    for (const label of ['Add icon', 'Remove tag plan', 'Change cover', 'Remove cover']) {
      expect(buttonNamed(label)).toBeUndefined()
    }
    expect(container.querySelector('#property-tags-input')).toBeNull()
    expect(container.textContent).toContain('plan')
    // Status shows in the ⋯ menu, with nothing to change it.
    act(() => buttonNamed('Page options').click())
    const status = [...document.querySelectorAll('[data-item]')].find((item) =>
      item.textContent.startsWith('Status'),
    )
    expect(status.textContent).toBe('StatusActive')
    expect(status.getAttribute('aria-disabled')).toBe('true')
  })

  it('drops any change to a read-only note, so nothing waits to save', async () => {
    await openIn({ root: VAULT, name: 'Notes', readOnly: true }, '> [!TIP] Remember\n> Text\n')
    const { editor } = container.querySelector('.note-content')
    const before = editor.getJSON()
    act(() => editor.view.dispatch(editor.state.tr.insertText('Typed ', 2)))
    // Input forced past the read-only field.
    const callout = container.querySelector('.callout-title')
    callout.value = 'Changed'
    act(() => callout.dispatchEvent(new Event('input')))
    await act(() => vi.advanceTimersByTimeAsync(2000))
    expect(editor.getJSON()).toEqual(before)
    expect(saveNote).not.toHaveBeenCalled()
  })

  it('offers no page action that would fail as read-only', async () => {
    await openIn({ root: VAULT, name: 'Notes', readOnly: true })
    expect(buttonNamed('History')).toBeUndefined()
    expect(buttonNamed('+ New page').getAttribute('aria-disabled')).toBe('true')
    expect(buttonNamed('Bin').getAttribute('aria-disabled')).toBe('true')
    act(() => buttonNamed('Page options').click())
    const items = [...document.querySelectorAll('[data-item]')].map((item) => item.textContent)
    expect(items).toContain('Copy file path')
    for (const label of ['Duplicate', 'Rename', 'Move to…', 'Version history', 'Move to Bin']) {
      expect(items).not.toContain(label)
    }
  })

  it('leaves a current vault editable, without the banner', async () => {
    await openIn({ root: VAULT, name: 'Notes', readOnly: false })
    expect(container.textContent).not.toContain('Read-only.')
    expect(container.querySelector('.note-content').getAttribute('contenteditable')).toBe('true')
    expect(container.querySelector('.note-title').readOnly).toBe(false)
    expect(container.querySelector('[data-block-handle]')).not.toBeNull()
  })
})

describe('App, a move that hasn’t reached the server', () => {
  it('says so plainly, keeping the move', async () => {
    const notice = 'Moved, but it hasn’t reached the server yet: the server stopped answering.'
    movePage.mockResolvedValue({ moves: [{ from: 'a.md', to: 'x/a.md' }], notice })
    await openWithPendingFold()
    listNotes.mockResolvedValue(AFTER)
    await moveInsideX()
    expect(container.querySelector('[role="alert"]').textContent).toContain(notice)
    expect(stored('folds')).toEqual({ 'x/a.md': [FOLD] })
  })
})

describe('App, tabs', () => {
  const TEXTS = { 'a.md': 'A text\n', 'x.md': 'X text\n', 'x/a.md': 'A text\n' }
  const note = (path) => ({ body: TEXTS[path], properties: {}, rev: 'r1' })
  const render = (initial = { items: BEFORE, last: { entry: BEFORE[0], note: note('a.md') } }) =>
    act(async () => root.render(<App vault={{ root: VAULT, name: 'Notes' }} initial={initial} />))
  // Each tab's title, the active one marked with `*`.
  const tabNames = () =>
    [...container.querySelectorAll('[role="tab"]')].map(
      (tab) => `${tab.getAttribute('aria-selected') === 'true' ? '*' : ''}${tab.textContent}`,
    )
  const tabNamed = (title) =>
    [...container.querySelectorAll('[role="tab"]')].find((tab) => tab.textContent === title)
  const shownText = () => container.querySelector('.note-content')?.editor.getText()
  const news = () => container.querySelector('p[role="status"].sr-only').textContent
  const row = (path) => container.querySelector(`nav [data-note-link="${path}"]`)
  const click = async (element, init = {}) => {
    await act(async () =>
      element.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ...init })),
    )
    await settle()
  }
  const press = async (init) => {
    const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init })
    await act(async () => window.dispatchEvent(event))
    await settle()
    return event
  }
  const saved = { status: 'saved', note: note('a.md'), merged: false }

  beforeEach(() => {
    readNote.mockImplementation(async (path) => note(path))
    saveNote.mockResolvedValue(saved)
  })
  afterEach(() =>
    readNote.mockImplementation(async () => ({
      body: '## Plan\n\nText\n',
      properties: {},
      rev: 'r1',
    })),
  )

  it('opens a Ctrl+clicked page in a background tab, the view staying as it is', async () => {
    await render()
    expect(tabNames()).toEqual(['*A'])
    await click(row('x.md'), { ctrlKey: true })
    expect(tabNames()).toEqual(['*A', 'X'])
    expect(shownText()).toBe('A text')
    expect(readNote).not.toHaveBeenCalledWith('x.md')
    expect(news()).toBe('Opened X in a new tab')
  })

  it('opens a middle-clicked page in a background tab too', async () => {
    await render()
    const press = new MouseEvent('auxclick', { bubbles: true, cancelable: true, button: 1 })
    await act(async () => row('x.md').dispatchEvent(press))
    expect(press.defaultPrevented).toBe(true)
    expect(tabNames()).toEqual(['*A', 'X'])
  })

  it('switches to a page Ctrl+Shift+clicked, in a new tab', async () => {
    await render()
    await click(row('x.md'), { ctrlKey: true, shiftKey: true })
    expect(tabNames()).toEqual(['A', '*X'])
    expect(shownText()).toBe('X text')
  })

  it('opens a plain click in the current tab, even with the page open in another', async () => {
    await render()
    await click(row('x.md'), { ctrlKey: true })
    await click(row('x.md'))
    expect(tabNames()).toEqual(['*X', 'X'])
    expect(shownText()).toBe('X text')
  })

  it('opens a palette result or Linked from entry in a new tab when Ctrl+clicked', async () => {
    linkedFrom.mockResolvedValue([{ path: 'x.md', title: 'X', snippet: 'See [[A]]' }])
    try {
      await render()
      await settle()
      const entry = container.querySelector('section[aria-label="Linked from"] li button')
      await click(entry, { ctrlKey: true })
      expect(tabNames()).toEqual(['*A', 'X'])
      // A turns recent once left.
      await click(row('x.md'))
      await press({ key: 'k', code: 'KeyK', ctrlKey: true })
      const recent = [...document.querySelectorAll('[role="option"]')].find((option) =>
        option.textContent.startsWith('A'),
      )
      await click(recent, { ctrlKey: true, shiftKey: true })
      expect(tabNames()).toEqual(['X', 'X', '*A'])
    } finally {
      linkedFrom.mockResolvedValue([])
    }
  })

  it('saves the note left before switching, and stays when that fails', async () => {
    await render()
    await click(row('x.md'), { ctrlKey: true })
    act(() => container.querySelector('.note-content').editor.commands.insertContent('Typed '))
    saveNote.mockRejectedValueOnce(new Error('Disk full'))
    await click(tabNamed('X'))
    expect(tabNames()).toEqual(['*A', 'X'])
    expect(shownText()).toContain('Typed')
    expect(container.querySelector('[role="alert"]').textContent).toContain(
      'Couldn’t save “A”, so it stays open. Your edits are still here.',
    )
    expect(readNote).not.toHaveBeenCalledWith('x.md')

    await click(tabNamed('X'))
    expect(tabNames()).toEqual(['A', '*X'])
    expect(shownText()).toBe('X text')
    expect(saveNote.mock.invocationCallOrder.at(-1)).toBeLessThan(
      readNote.mock.invocationCallOrder.at(-1),
    )
  })

  it('opens, steps through, closes and reopens tabs from the keyboard', async () => {
    await render()
    const opened = await press({ key: 't', code: 'KeyT', ctrlKey: true })
    expect(opened.defaultPrevented).toBe(true)
    expect(tabNames()).toEqual(['A', '*New tab'])
    // The New tab lists the pages opened lately and says how to search.
    expect(container.querySelector('main h1').textContent).toBe('New tab')
    expect(container.querySelector('main').textContent).toContain('Ctrl+K')
    const recent = container.querySelector('section[aria-labelledby="new-tab-recent"]')
    expect(recent.querySelector('button').textContent).toBe('A')

    await press({ key: '1', code: 'Digit1', ctrlKey: true })
    expect(tabNames()).toEqual(['*A', 'New tab'])
    expect(shownText()).toBe('A text')
    await press({ key: '9', code: 'Digit9', ctrlKey: true })
    expect(tabNames()).toEqual(['A', '*New tab'])
    await press({ key: 'Tab', ctrlKey: true })
    expect(tabNames()).toEqual(['*A', 'New tab'])
    await press({ key: 'Tab', ctrlKey: true, shiftKey: true })
    expect(tabNames()).toEqual(['A', '*New tab'])

    await press({ key: '1', code: 'Digit1', ctrlKey: true })
    await press({ key: 'w', code: 'KeyW', ctrlKey: true })
    expect(tabNames()).toEqual(['*New tab'])
    expect(news()).toBe('Closed A')
    // The last tab closing leaves a New tab, never none.
    await press({ key: 'w', code: 'KeyW', ctrlKey: true })
    expect(tabNames()).toEqual(['*New tab'])

    await press({ key: 'T', code: 'KeyT', ctrlKey: true, shiftKey: true })
    expect(tabNames()).toEqual(['*A', 'New tab'])
    expect(shownText()).toBe('A text')
    expect(news()).toBe('Reopened A')
  })

  it('leaves tab keys alone while the palette is open', async () => {
    await render()
    await press({ key: 'k', code: 'KeyK', ctrlKey: true })
    const event = await press({ key: 't', code: 'KeyT', ctrlKey: true })
    expect(event.defaultPrevented).toBe(false)
    expect(tabNames()).toEqual(['*A'])
  })

  it('restores the tabs and the active one, dropping pages gone since', async () => {
    const kept = [
      { kind: 'note', path: 'a.md' },
      { kind: 'calendar' },
      { kind: 'note', path: 'gone.md' },
      { kind: 'note', path: 'x.md' },
    ]
    localStorage.setItem(`cortexmd.tabs:${VAULT}`, JSON.stringify({ tabs: kept, active: 3 }))
    await render(null)
    await settle()
    expect(tabNames()).toEqual(['A', 'Calendar', '*X'])
    expect(shownText()).toBe('X text')
    expect(stored('tabs')).toEqual({ tabs: [kept[0], kept[1], kept[3]], active: 2 })
  })

  it('shows the tab to the right when the active tab’s page goes to the Bin', async () => {
    await render()
    await click(row('x.md'), { ctrlKey: true })
    listNotes.mockResolvedValue([BEFORE[1]])
    await runPageAction('Move to Bin')
    expect(tabNames()).toEqual(['*X'])
    expect(shownText()).toBe('X text')
  })

  it('follows a moved page', async () => {
    await render()
    await click(row('x.md'), { ctrlKey: true })
    listNotes.mockResolvedValue(AFTER)
    await moveInsideX()
    expect(tabNames()).toEqual(['*A', 'X'])
    expect(stored('tabs').tabs).toEqual([
      { kind: 'note', path: 'x/a.md' },
      { kind: 'note', path: 'x.md' },
    ])
  })

  it('opens a page in a new tab from its ⋯ menu', async () => {
    await render()
    await runPageAction('Open in new tab')
    expect(tabNames()).toEqual(['A', '*A'])
    expect(shownText()).toBe('A text')
  })

  it('requests an agent review from the open page’s ⋯ menu, as the palette does', async () => {
    const writeText = vi.fn(async () => {})
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    try {
      await render()
      await runPageAction('Request agent review: comments and changes')
      expect(writeText).toHaveBeenCalledOnce()
      expect(writeText.mock.calls[0][0]).toContain(
        '“A” (a.md) with the kb_review_note tool, mode suggest',
      )
      expect(news()).toBe('Copied the review prompt for your agent')
    } finally {
      delete navigator.clipboard
    }
  })

  it('offers review only for the open page', async () => {
    await render()
    const options = container.querySelector('nav button[aria-label="Options for X"]')
    act(() => options.click())
    await settle()
    const items = [...document.querySelectorAll('[data-item]')].map((item) => item.textContent)
    expect(items).toContain('Open in new tab')
    expect(items.some((item) => item.startsWith('Request agent review'))).toBe(false)
  })
})

describe('App, on a phone', () => {
  // A narrow touch screen matches the phone layout's query; anything else doesn't.
  const screen = (phone) => {
    window.matchMedia = (query) => ({
      matches: phone && query === COMPACT_QUERY,
      addEventListener() {},
      removeEventListener() {},
    })
  }
  afterEach(() => delete window.matchMedia)

  const render = (initial = { items: BEFORE, last: null }) =>
    act(async () => root.render(<App vault={{ root: VAULT, name: 'Notes' }} initial={initial} />))
  const pageList = () => container.querySelector('nav[aria-label="Notes"]')
  const mainArea = () => container.querySelector('main').parentElement
  const tab = (label) =>
    [...container.querySelectorAll('nav[aria-label="Main"] button')].find(
      (button) => button.textContent === label,
    )
  const shown = (element) => !element.closest('[hidden]')

  it('shows the page list with bottom navigation when no page is open', async () => {
    screen(true)
    await render()
    expect(shown(pageList())).toBe(true)
    expect(shown(mainArea())).toBe(false)
    expect(tab('Pages').getAttribute('aria-current')).toBe('page')
  })

  it('opens a page in place of the list, and Pages brings the list back over it', async () => {
    screen(true)
    await render()
    await act(async () => container.querySelector('[data-note-link="a.md"]').click())
    await settle()
    expect(shown(pageList())).toBe(false)
    expect(shown(container.querySelector('.note-content'))).toBe(true)
    expect(tab('Pages').hasAttribute('aria-current')).toBe(false)

    await act(async () => tab('Pages').click())
    expect(shown(pageList())).toBe(true)
    // Hidden, not closed, so what was typed stays.
    expect(container.querySelector('.note-content')).not.toBeNull()
    expect(shown(container.querySelector('.note-content'))).toBe(false)
  })

  it('captures from the Capture tab and opens the inbox page it went to', async () => {
    screen(true)
    const inbox = { path: 'inbox/2026-12-07.md', title: '2026-12-07' }
    capture.mockResolvedValue(inbox.path)
    await render()
    listNotes.mockResolvedValue([...BEFORE, inbox])
    await act(async () => tab('Capture').click())
    const field = document.querySelector('input[aria-label="What to capture"]')
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(field, 'Idea')
      field.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () => field.form.requestSubmit())
    await settle()
    expect(capture).toHaveBeenCalledWith('Idea')
    expect(document.querySelector('[aria-labelledby="capture-title"]')).toBeNull()
    expect(readNote).toHaveBeenLastCalledWith(inbox.path)
    expect(shown(container.querySelector('.note-content'))).toBe(true)
    expect(container.querySelector('[role="status"].sr-only').textContent).toBe(
      'Saved to 2026-12-07',
    )
  })

  it('shows no tabs, and opens every click and key in place', async () => {
    screen(true)
    await render()
    expect(container.querySelector('[role="tablist"]')).toBeNull()
    expect(container.querySelector('[role="tabpanel"]')).toBeNull()
    await act(async () =>
      container
        .querySelector('[data-note-link="a.md"]')
        .dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true })),
    )
    await settle()
    expect(shown(container.querySelector('.note-content'))).toBe(true)
    const key = new KeyboardEvent('keydown', { key: 't', ctrlKey: true, cancelable: true })
    act(() => window.dispatchEvent(key))
    expect(key.defaultPrevented).toBe(false)
    expect(localStorage.getItem(`cortexmd.tabs:${VAULT}`)).toBeNull()
  })

  it('keeps the desktop layout in a narrow window without a touch screen', async () => {
    screen(false)
    await render()
    expect(container.querySelector('nav[aria-label="Main"]')).toBeNull()
    expect(shown(pageList())).toBe(true)
    expect(shown(mainArea())).toBe(true)
    expect(container.firstChild.className).toContain(
      'grid-cols-[clamp(16rem,30vw,24rem)_minmax(0,1fr)]',
    )
  })
})
