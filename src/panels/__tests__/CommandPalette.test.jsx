// @vitest-environment jsdom
import { StrictMode, act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { HISTORY_COMMAND, NEW_PAGE_COMMAND } from '../palette.js'
import { CommandPalette } from '../CommandPalette.jsx'

const searchNotes = vi.fn()
vi.mock('../../vault/vault.js', () => ({
  searchNotes: (query) => searchNotes(query),
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// jsdom has no layout, so scrolling into view is a no-op.
Element.prototype.scrollIntoView = () => {}

const commands = [NEW_PAGE_COMMAND, HISTORY_COMMAND]
const titles = new Map([
  ['projects.md', 'Projects'],
  ['projects/cortex.md', 'CortexMD'],
])

let root, container, opener, onRun, onClose

// The app renders under StrictMode, which mounts effects twice in development.
function mount(recent = [], pageTitles = titles) {
  const palette = createElement(CommandPalette, {
    commands,
    recent,
    titles: pageTitles,
    onRun,
    onClose,
  })
  act(() => root.render(createElement(StrictMode, null, palette)))
}

beforeEach(() => {
  vi.useFakeTimers()
  searchNotes.mockReset().mockResolvedValue([])
  opener = document.body.appendChild(document.createElement('button'))
  opener.focus()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onRun = vi.fn()
  onClose = vi.fn(() => root.render(null))
  mount()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  opener.remove()
  vi.useRealTimers()
})

const input = () => container.querySelector('input')
const options = () => [...container.querySelectorAll('[role="option"]')]
const selected = () => container.querySelector('[aria-selected="true"]')?.textContent

function press(key, init = {}) {
  const { keyCode, ...rest } = init
  const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...rest })
  if (keyCode !== undefined) Object.defineProperty(event, 'keyCode', { value: keyCode })
  act(() => {
    input().dispatchEvent(event)
  })
}

// Types `text` without waiting for the search.
function typeOnly(text) {
  const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  act(() => {
    setValue.call(input(), text)
    input().dispatchEvent(new Event('input', { bubbles: true }))
  })
}

// Past the search delay, then let the search promise settle.
async function settle() {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(200)
  })
}

async function type(text) {
  typeOnly(text)
  await settle()
}

const hit = (title) => ({ path: `notes/${title.toLowerCase()}.md`, title, snippet: '' })
const opened = (title) => ({ kind: 'open', path: `notes/${title.toLowerCase()}.md`, title })

describe('CommandPalette', () => {
  it('opens focused on the input, listing the commands, under StrictMode', () => {
    expect(document.activeElement).toBe(input())
    expect(options().map((option) => option.textContent)).toEqual([
      `New page${NEW_PAGE_COMMAND.hint}`,
      `Show page history${HISTORY_COMMAND.hint}`,
    ])
    expect(input().getAttribute('aria-activedescendant')).toBe(options()[0].id)
  })

  it('lists recent pages before the commands on an empty query, with parent paths', () => {
    mount([
      { path: 'projects/cortex/plan.md', title: 'Plan' },
      { path: 'inbox.md', title: 'Inbox' },
    ])
    const groups = [...container.querySelectorAll('[role="group"]')]
    expect(groups.map((group) => group.getAttribute('aria-label'))).toEqual(['Recent', 'Commands'])
    expect(options().map((option) => option.textContent)).toEqual([
      'Plan, in Projects / CortexMD',
      'Inbox',
      `New page${NEW_PAGE_COMMAND.hint}`,
      `Show page history${HISTORY_COMMAND.hint}`,
    ])
    press('Enter')
    expect(onRun).toHaveBeenCalledWith(
      { kind: 'open', path: 'projects/cortex/plan.md', title: 'Plan' },
      opener,
    )
  })

  it('hides recent pages once something is typed', async () => {
    mount([{ path: 'inbox.md', title: 'Inbox' }])
    await type('page')
    expect(container.querySelector('[role="group"][aria-label="Recent"]')).toBeNull()
  })

  it('shows a search hit’s parent path', async () => {
    searchNotes.mockResolvedValue([
      { path: 'projects/plan.md', title: 'Plan', snippet: 'goals' },
      { path: 'plan.md', title: 'Plan', snippet: 'other' },
    ])
    await type('plan')
    expect(options()[0].textContent).toBe('Plan, in Projectsgoals')
    expect(options()[1].textContent).toBe('Planother')
  })

  it('moves the highlight with the arrow keys, wrapping around', () => {
    press('ArrowDown')
    expect(selected()).toMatch(/^Show page history/)
    press('ArrowDown')
    expect(selected()).toMatch(/^New page/)
    press('ArrowUp')
    expect(selected()).toMatch(/^Show page history/)
  })

  it('keeps the highlight on its page as the notes list reloads', () => {
    const recent = [
      { path: 'inbox.md', title: 'Inbox' },
      { path: 'plan.md', title: 'Plan' },
      { path: 'ideas.md', title: 'Ideas' },
    ]
    mount(recent)
    press('ArrowDown')
    press('ArrowDown')
    expect(selected()).toBe('Ideas')
    // Another app binned Inbox: the list and the titles come back new.
    mount(
      recent.slice(1).map((note) => ({ ...note })),
      new Map(titles),
    )
    expect(selected()).toBe('Ideas')
    press('Enter')
    expect(onRun).toHaveBeenCalledWith({ kind: 'open', path: 'ideas.md', title: 'Ideas' }, opener)
  })

  it('lists matching notes before commands and opens one with Enter', async () => {
    searchNotes.mockResolvedValue([hit('Plan')])
    await type('new')
    expect(searchNotes).toHaveBeenCalledWith('new')
    expect(options()[0].textContent).toMatch(/^Plan/)
    press('Enter')
    expect(onClose).toHaveBeenCalled()
    expect(onRun).toHaveBeenCalledWith(opened('Plan'), opener)
  })

  it('never opens a hit from an older query: Enter waits for the new results', async () => {
    searchNotes.mockResolvedValueOnce([hit('Budget')])
    await type('budget')
    searchNotes.mockResolvedValueOnce([hit('Travel')])
    typeOnly('travel')
    // The old hit stays on screen, faded, while the new search runs.
    expect(options()[0].textContent).toMatch(/^Budget/)
    expect(container.querySelector('[role="listbox"]').getAttribute('aria-busy')).toBe('true')
    press('Enter')
    expect(onRun).not.toHaveBeenCalled()
    await settle()
    expect(onRun).toHaveBeenCalledOnce()
    expect(onRun).toHaveBeenCalledWith(opened('Travel'), opener)
  })

  it('runs a highlighted command at once, even while notes are still loading', () => {
    searchNotes.mockResolvedValue([hit('Newsletter')])
    typeOnly('new')
    press('Enter')
    expect(onRun).toHaveBeenCalledWith({ kind: 'create' }, opener)
  })

  it('drops a waiting Enter when the query changes again', async () => {
    searchNotes.mockResolvedValue([hit('Travel')])
    typeOnly('tra')
    press('Enter')
    typeOnly('travel')
    await settle()
    expect(onRun).not.toHaveBeenCalled()
  })

  it('ignores keys an input method is composing, in WebKit too', () => {
    press('Enter', { keyCode: 229 })
    press('Escape', { isComposing: true })
    expect(onRun).not.toHaveBeenCalled()
    expect(onClose).not.toHaveBeenCalled()
  })

  it('keeps focus in the input when clicking inside the dialog', () => {
    const header = container.querySelector('[role="group"] p')
    const event = new MouseEvent('mousedown', { bubbles: true, cancelable: true })
    act(() => header.dispatchEvent(event))
    expect(event.defaultPrevented).toBe(true)
    expect(onClose).not.toHaveBeenCalled()
  })

  it('closes on a backdrop click, returning focus', () => {
    const backdrop = container.firstChild
    const event = new MouseEvent('mousedown', { bubbles: true, cancelable: true })
    act(() => backdrop.dispatchEvent(event))
    expect(onClose).toHaveBeenCalled()
    // The click's own focus step would otherwise blur the restored element.
    expect(event.defaultPrevented).toBe(true)
    expect(document.activeElement).toBe(opener)
  })

  it('closes with the shortcut that opened it', () => {
    const apple = /Mac|iPhone|iPad/.test(navigator.platform)
    press('k', apple ? { metaKey: true } : { ctrlKey: true })
    expect(onClose).toHaveBeenCalled()
    expect(document.activeElement).toBe(opener)
  })

  it('says so when nothing matches', async () => {
    await type('zzz')
    expect(options()).toEqual([])
    expect(container.textContent).toContain('No notes or commands match.')
  })

  it('runs a command on click, leaving focus to the action', () => {
    act(() => options()[1].click())
    expect(onRun).toHaveBeenCalledWith({ kind: 'history' }, opener)
    expect(document.activeElement).not.toBe(opener)
  })

  it('keeps Tab inside and closes on Esc, returning focus', () => {
    press('Tab')
    expect(document.activeElement).toBe(input())
    press('Escape')
    expect(onClose).toHaveBeenCalled()
    expect(onRun).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(opener)
  })
})
