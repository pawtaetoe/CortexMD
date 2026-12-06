// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Breadcrumbs } from '../Breadcrumbs.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const titles = new Map([
  ['a.md', 'Area'],
  ['a/b.md', 'Books'],
  ['a/b/c.md', 'Classics'],
  ['a/b/c/d.md', 'Dumas'],
])

let root, container, onOpen

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onOpen = vi.fn()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

function mount(path, title) {
  act(() => root.render(createElement(Breadcrumbs, { path, title, titles, onOpen })))
}

const items = () => [...container.querySelectorAll('li')].map((item) => item.textContent)
const buttons = () => [...container.querySelectorAll('button')]

describe('Breadcrumbs', () => {
  it('shows nothing for a top-level page', () => {
    mount('a.md', 'Area')
    expect(container.innerHTML).toBe('')
  })

  it('trails the holding pages, then the page itself, not a link', () => {
    mount('a/b/c.md', 'Classics')
    expect(container.querySelector('nav').getAttribute('aria-label')).toBe('Breadcrumb')
    expect(items()).toEqual(['Area', '/Books', '/Classics'])
    expect(buttons().map((button) => button.textContent)).toEqual(['Area', 'Books'])
    expect(container.querySelector('[aria-current="page"]').textContent).toBe('Classics')
  })

  it('opens a holding page on click, the cursor in its text', () => {
    mount('a/b/c.md', 'Classics')
    act(() => buttons()[1].click())
    expect(onOpen).toHaveBeenCalledWith({ path: 'a/b.md', title: 'Books' }, 'body')
  })

  it('shows four crumbs in full', () => {
    mount('a/b/c/d.md', 'Dumas')
    expect(items()).toEqual(['Area', '/Books', '/Classics', '/Dumas'])
  })

  it('folds the middle of a longer trail into an ellipsis naming it', () => {
    mount('a/b/c/d/e.md', 'Essays')
    expect(container.querySelector('nav').title).toBe('Area / Books / Classics / Dumas / Essays')
    expect(buttons().map((button) => button.textContent)).toEqual(['Area', '…', 'Dumas'])
    const ellipsis = buttons()[1]
    expect(ellipsis.getAttribute('aria-label')).toBe('Show Books / Classics')
    expect(ellipsis.getAttribute('aria-expanded')).toBe('false')
    expect(container.querySelector('[aria-current="page"]').textContent).toBe('Essays')
  })

  it('lists the folded pages in a menu, each opening its page', () => {
    mount('a/b/c/d/e.md', 'Essays')
    act(() => buttons()[1].click())
    expect(buttons()[1].getAttribute('aria-expanded')).toBe('true')
    const menu = container.querySelector('[role="menu"]')
    expect(menu.getAttribute('aria-label')).toBe('Folded pages')
    const entries = [...menu.querySelectorAll('[role="menuitem"]')]
    expect(entries.map((entry) => entry.textContent)).toEqual(['Books', 'Classics'])
    expect(document.activeElement).toBe(entries[0])
    act(() => entries[1].click())
    expect(onOpen).toHaveBeenCalledWith({ path: 'a/b/c.md', title: 'Classics' }, 'body')
    expect(container.querySelector('[role="menu"]')).toBeNull()
  })

  it('closes the folded pages’ menu on Esc, focus back on the ellipsis', () => {
    mount('a/b/c/d/e.md', 'Essays')
    act(() => buttons()[1].click())
    const menu = container.querySelector('[role="menu"]')
    act(() => {
      menu.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    })
    expect(container.querySelector('[role="menu"]')).toBeNull()
    expect(document.activeElement).toBe(buttons()[1])
  })

  it('names a folder with no page of its own, with nothing to open', () => {
    mount('meetings/standup.md', 'Standup')
    expect(items()).toEqual(['meetings', '/Standup'])
    expect(buttons()).toEqual([])
  })
})
