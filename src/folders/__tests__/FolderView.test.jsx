// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { FolderView } from '../FolderView.jsx'
import { editProperties, folderView } from '../../vault/vault.js'

vi.mock('../../vault/vault.js', () => ({
  folderView: vi.fn(),
  editProperties: vi.fn(async () => 'r2'),
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const card = (name, properties) => ({
  path: `board/${name.toLowerCase()}.md`,
  title: name,
  icon: null,
  rev: 'r1',
  properties,
})
const NOTES = [
  card('Ship', { title: 'Ship', status: 'active', points: 3, done: false }),
  card('Plan', { title: 'Plan', status: 'backlog', points: 8, owner: 'Ana' }),
  card('Idea', { title: 'Idea' }),
]
let root, container, props

async function render(extra = {}) {
  props = {
    path: 'board.md',
    title: 'Board',
    view: 'table',
    onView: vi.fn(),
    titles: new Map([['board.md', 'Board']]),
    version: 1,
    readOnly: false,
    onOpen: vi.fn(),
    onCreate: vi.fn(),
    onChanged: vi.fn(),
    onNews: vi.fn(),
    onPageMenu: vi.fn(),
    pageMenuOpen: false,
    ...extra,
  }
  await act(async () => root.render(createElement(FolderView, props)))
  await settle()
}

// Lets queued writes and loads finish.
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)))
const click = (element) => act(() => element.click())
const key = (element, name, options = {}) =>
  act(() =>
    element.dispatchEvent(
      new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true, ...options }),
    ),
  )
const button = (name) =>
  [...container.querySelectorAll('button')].find(
    (element) => (element.getAttribute('aria-label') ?? element.textContent.trim()) === name,
  )
const header = (name) =>
  [...container.querySelectorAll('thead th')].find(
    (cell) => cell.querySelector('span').textContent === name,
  )
const rowTitles = () =>
  [...container.querySelectorAll('tbody th')].map((cell) => cell.textContent.trim())
const headers = () =>
  [...container.querySelectorAll('thead th')].map((cell) => cell.textContent.replace(/[▲▼]/, ''))
const column = (label) =>
  [...container.querySelectorAll('section')].find((section) =>
    section.querySelector('h2').textContent.startsWith(label),
  )
const cards = (label) =>
  [...column(label).querySelectorAll('[data-card]')].map((each) => each.textContent.trim())
const cardButton = (title) =>
  [...container.querySelectorAll('[data-card]')].find((each) => each.textContent.trim() === title)
function type(input, value) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  act(() => {
    setter.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
}
// jsdom has no DragEvent, so drags are plain events carrying a fake dataTransfer.
function drag(type, element) {
  const dragEvent = new Event(type, { bubbles: true, cancelable: true })
  dragEvent.dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  act(() => element.dispatchEvent(dragEvent))
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  // The index as the writes leave it.
  let stored = structuredClone(NOTES)
  folderView.mockReset()
  folderView.mockImplementation(async () => ({ notes: structuredClone(stored), more: false }))
  editProperties.mockReset()
  editProperties.mockImplementation(async (path, edits) => {
    stored = stored.map((note) => {
      if (note.path !== path) return note
      const properties = { ...note.properties }
      for (const [name, value] of edits) {
        if (value === null) delete properties[name]
        else properties[name] = value
      }
      return { ...note, properties }
    })
    return 'r2'
  })
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  document.body.innerHTML = ''
})

describe('FolderView, Table', () => {
  it('shows a row per sub-page and a column per frontmatter key, by title', async () => {
    await render()
    expect(folderView).toHaveBeenCalledWith('board.md')
    expect(headers()).toEqual(['Title', 'Status', 'done', 'owner', 'points'])
    expect(rowTitles()).toEqual(['Idea', 'Plan', 'Ship'])
    expect(container.textContent).toContain('3 pages')
  })

  it('sorts by a column, and the other way on a second click', async () => {
    await render()
    await click(header('points').querySelector('button'))
    expect(rowTitles()).toEqual(['Ship', 'Plan', 'Idea'])
    expect(header('points').getAttribute('aria-sort')).toBe('ascending')
    await click(header('points').querySelector('button'))
    expect(rowTitles()).toEqual(['Plan', 'Ship', 'Idea'])
    expect(header('points').getAttribute('aria-sort')).toBe('descending')
  })

  it('opens a page from its title', async () => {
    await render()
    await click(button('Plan'))
    expect(props.onOpen).toHaveBeenCalledWith(NOTES[1])
  })

  it('writes a text cell on Enter, keeping a number a number', async () => {
    await render()
    const input = container.querySelector('input[aria-label="points of Plan"]')
    type(input, '13')
    await key(input, 'Enter')
    await settle()
    expect(editProperties).toHaveBeenCalledWith('board/plan.md', [['points', 13]])
    expect(props.onChanged).toHaveBeenCalled()
    expect(folderView).toHaveBeenCalledTimes(2)
  })

  it('puts the value back on Escape, writing nothing', async () => {
    await render()
    const input = container.querySelector('input[aria-label="owner of Plan"]')
    type(input, 'Bo')
    await key(input, 'Escape')
    expect(input.value).toBe('Ana')
    await act(async () => input.blur())
    expect(editProperties).not.toHaveBeenCalled()
  })

  it('writes a yes/no box at once', async () => {
    await render()
    const box = container.querySelector('input[type="checkbox"]')
    await click(box)
    await settle()
    expect(editProperties).toHaveBeenCalledWith('board/ship.md', [['done', true]])
  })

  it('picks a status from the property bar’s list', async () => {
    await render()
    const row = [...container.querySelectorAll('tbody tr')].find((each) =>
      each.textContent.includes('Ship'),
    )
    await click(row.querySelector('[aria-haspopup="listbox"]'))
    const done = [...document.querySelectorAll('[role="option"]')].find((option) =>
      option.textContent.includes('Done'),
    )
    await click(done)
    await settle()
    expect(editProperties).toHaveBeenCalledWith('board/ship.md', [['status', 'done']])
  })

  it('says why a write failed and shows the page’s value again', async () => {
    editProperties.mockRejectedValueOnce(Object.assign(new Error('stale'), { code: 'STALE_REV' }))
    await render()
    const input = container.querySelector('input[aria-label="owner of Plan"]')
    type(input, 'Bo')
    await key(input, 'Enter')
    await settle()
    expect(container.querySelector('[role="alert"]').textContent).toContain(
      'Couldn’t change owner of “Plan”. It kept changing elsewhere',
    )
    expect(input.value).toBe('Ana')
    expect(props.onChanged).not.toHaveBeenCalled()
  })

  it('edits nothing in a read-only vault', async () => {
    await render({ readOnly: true })
    expect(container.querySelector('tbody input:not([disabled])')).toBeNull()
    expect(container.querySelector('tbody [aria-haspopup="listbox"]')).toBeNull()
    expect(container.querySelector('tbody').textContent).toContain('Active')
  })

  it('draws only the rows in sight of a long folder', async () => {
    const many = Array.from({ length: 2000 }, (_, at) =>
      card(`Card ${String(at).padStart(4, '0')}`, { status: 'active' }),
    )
    folderView.mockImplementation(async () => ({ notes: many, more: true }))
    await render()
    const drawn = container.querySelectorAll('tbody th').length
    expect(drawn).toBeGreaterThan(10)
    expect(drawn).toBeLessThan(100)
    expect(container.querySelector('table').getAttribute('aria-rowcount')).toBe('2001')
    expect(container.textContent).toContain('The first 2,000 pages by title')
  })
})

describe('FolderView, states', () => {
  it('offers a page inside when there are none', async () => {
    folderView.mockImplementation(async () => ({ notes: [], more: false }))
    await render()
    await click(button('Add a page inside'))
    expect(props.onCreate).toHaveBeenCalledWith('board.md')
  })

  it('says listing failed, with a retry', async () => {
    folderView.mockRejectedValueOnce(new Error('index busy'))
    await render()
    expect(container.querySelector('[role="alert"]').textContent).toContain('index busy')
    await click(button('Retry'))
    await settle()
    expect(rowTitles()).toEqual(['Idea', 'Plan', 'Ship'])
  })

  it('switches views from its strip', async () => {
    await render()
    const kanban = [...container.querySelectorAll('[role="radio"]')].find(
      (each) => each.textContent === 'Kanban',
    )
    await click(kanban)
    expect(props.onView).toHaveBeenCalledWith('kanban')
  })
})

describe('FolderView, Kanban', () => {
  it('groups cards by status under named columns', async () => {
    await render({ view: 'kanban' })
    expect(cards('Active')).toEqual(['Ship'])
    expect(cards('Backlog')).toEqual(['Plan'])
    expect(cards('No status')).toEqual(['Idea'])
    expect(column('Review').querySelector('h2').textContent).toBe('Review0 pages')
  })

  it('moves a card a column over with Alt+arrow keys, keeping focus on it', async () => {
    await render({ view: 'kanban' })
    const ship = cardButton('Ship')
    ship.focus()
    await key(ship, 'ArrowRight', { altKey: true })
    expect(cards('Review')).toEqual(['Ship'])
    await settle()
    expect(editProperties).toHaveBeenCalledWith('board/ship.md', [['status', 'review']])
    expect(props.onNews).toHaveBeenCalledWith('Moved Ship to Review')
    expect(document.activeElement).toBe(cardButton('Ship'))
  })

  it('moves nowhere past the first column, or without Alt', async () => {
    await render({ view: 'kanban' })
    await key(cardButton('Ship'), 'ArrowLeft', { altKey: true })
    await key(cardButton('Ship'), 'ArrowRight')
    await settle()
    expect(editProperties).not.toHaveBeenCalled()
  })

  it('removes the status of a card moved to No status', async () => {
    await render({ view: 'kanban' })
    const plan = cardButton('Plan')
    drag('dragstart', plan.parentElement)
    drag('dragover', column('No status'))
    expect(column('No status').className).toContain('ring-1')
    drag('drop', column('No status'))
    await settle()
    expect(editProperties).toHaveBeenCalledWith('board/plan.md', [['status', null]])
    expect(props.onNews).toHaveBeenCalledWith('Moved Plan to No status')
  })

  it('moves a card by its status menu, for touch and screen readers', async () => {
    await render({ view: 'kanban' })
    const idea = cardButton('Idea').closest('li')
    await click(idea.querySelector('[aria-haspopup="listbox"]'))
    const active = [...document.querySelectorAll('[role="option"]')].find((option) =>
      option.textContent.includes('Active'),
    )
    await click(active)
    // In the index's order.
    expect(cards('Active')).toEqual(['Ship', 'Idea'])
    expect(document.activeElement).toBe(cardButton('Idea'))
    await settle()
    expect(editProperties).toHaveBeenCalledWith('board/idea.md', [['status', 'active']])
  })

  it('moves nothing in a read-only vault', async () => {
    await render({ view: 'kanban', readOnly: true })
    expect(cardButton('Ship').parentElement.getAttribute('draggable')).toBe('false')
    await key(cardButton('Ship'), 'ArrowRight', { altKey: true })
    expect(container.querySelector('li [aria-haspopup="listbox"]')).toBeNull()
    expect(editProperties).not.toHaveBeenCalled()
  })
})
