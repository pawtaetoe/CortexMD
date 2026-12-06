// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { App } from '../App.jsx'
import { toggleFold } from '../editor/extensions/headingFolds.js'
import { listNotes, movePage } from '../vault.js'

vi.mock('../vault.js', async (importOriginal) => ({
  ...(await importOriginal()),
  binPage: vi.fn(async () => {}),
  linkedFrom: vi.fn(async () => []),
  listNotes: vi.fn(),
  movePage: vi.fn(),
  onVaultChanged: vi.fn(async () => () => {}),
  pageInfo: vi.fn(async () => ({ modified: 0, words: 2 })),
  readNote: vi.fn(async () => ({ body: '## Plan\n\nText\n', properties: {}, rev: 'r1' })),
  saveNote: vi.fn(),
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// jsdom has no layout.
Element.prototype.scrollIntoView = () => {}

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
  movePage.mockResolvedValue([{ from: 'a.md', to: 'x/a.md' }])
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
