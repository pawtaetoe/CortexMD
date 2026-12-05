// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Sidebar } from '../Sidebar.jsx'

vi.mock('../../vault.js', () => ({
  searchNotes: async () => [],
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

describe('Sidebar', () => {
  it('lists top-level pages with no built-in sections', () => {
    render()
    expect(reachable()).toEqual(['Cortex', 'Reading'])
    expect(container.querySelector('h2')).toBeNull()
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
})
