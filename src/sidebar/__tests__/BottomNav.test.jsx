// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { BottomNav } from '../BottomNav.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container
const handlers = {}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  for (const name of ['onPages', 'onSearch', 'onCapture', 'onCalendar']) handlers[name] = vi.fn()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const show = (props = {}) =>
  act(() => root.render(<BottomNav current={null} {...handlers} {...props} />))
const tab = (label) =>
  [...container.querySelectorAll('nav button')].find((button) => button.textContent === label)

describe('BottomNav', () => {
  it('offers Pages, Search, Capture and Calendar in a labelled navigation bar', () => {
    show()
    const nav = container.querySelector('nav')
    expect(nav.getAttribute('aria-label')).toBe('Main')
    expect([...nav.querySelectorAll('button')].map((button) => button.textContent)).toEqual([
      'Pages',
      'Search',
      'Capture',
      'Calendar',
    ])
  })

  it('makes every tab at least 56 px tall and clear of the gesture area', () => {
    show()
    for (const label of ['Pages', 'Search', 'Capture', 'Calendar']) {
      expect(tab(label).className).toContain('min-h-14')
    }
    expect(container.querySelector('nav').className).toContain('pb-[env(safe-area-inset-bottom)]')
  })

  it('marks the view showing as current, and none while a page is open', () => {
    show({ current: 'pages' })
    expect(tab('Pages').getAttribute('aria-current')).toBe('page')
    expect(tab('Calendar').hasAttribute('aria-current')).toBe(false)
    show({ current: 'calendar' })
    expect(tab('Calendar').getAttribute('aria-current')).toBe('page')
    expect(tab('Pages').hasAttribute('aria-current')).toBe(false)
    show({ current: null })
    expect(container.querySelector('[aria-current]')).toBeNull()
  })

  it('runs each tab’s action, handing Search and Capture their button', () => {
    show()
    act(() => tab('Pages').click())
    act(() => tab('Search').click())
    act(() => tab('Capture').click())
    act(() => tab('Calendar').click())
    expect(handlers.onPages).toHaveBeenCalledOnce()
    expect(handlers.onSearch).toHaveBeenCalledWith(tab('Search'))
    expect(handlers.onCapture).toHaveBeenCalledWith(tab('Capture'))
    expect(handlers.onCalendar).toHaveBeenCalledOnce()
  })

  it('turns Capture off in a read-only vault, still focusable to say why', () => {
    show({ readOnly: true })
    expect(tab('Capture').getAttribute('aria-disabled')).toBe('true')
    expect(tab('Capture').title).toMatch(/newer version/i)
    act(() => tab('Capture').click())
    expect(handlers.onCapture).not.toHaveBeenCalled()
  })
})
