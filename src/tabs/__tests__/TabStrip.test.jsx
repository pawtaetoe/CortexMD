// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TabStrip } from '../TabStrip.jsx'
import { CALENDAR_TAB, NEW_TAB, activateTab, noteTab, startTabs } from '../tabs.js'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const TITLES = new Map([
  ['a.md', 'Alpha'],
  ['server:b.md', 'Beta'],
])
const ICONS = new Map([['a.md', '🚀']])

let root, container, handlers

// Tabs holding `targets`, the one at `active` shown.
function tabsOf(targets, active) {
  const tabs = targets.map((target) => startTabs(target).tabs[0])
  return activateTab({ tabs, active: tabs[0].id, closed: [] }, tabs[active].id)
}

function render(state, props = {}) {
  act(() =>
    root.render(
      <TabStrip state={state} ready titles={TITLES} icons={ICONS} {...handlers} {...props} />,
    ),
  )
  return state
}

const tabs = () => [...container.querySelectorAll('[role="tab"]')]
const tabNamed = (title) => tabs().find((tab) => tab.textContent.includes(title))
const press = (element, init) =>
  act(() =>
    element.dispatchEvent(
      new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...init }),
    ),
  )
function drag(type, element, clientX = 0) {
  const event = new Event(type, { bubbles: true, cancelable: true })
  event.dataTransfer = { setData: vi.fn(), effectAllowed: '', dropEffect: '' }
  event.clientX = clientX
  act(() => element.dispatchEvent(event))
  return event
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  handlers = { onSelect: vi.fn(), onClose: vi.fn(), onNew: vi.fn(), onMove: vi.fn() }
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

describe('TabStrip', () => {
  it('lists each tab with its icon and title, the active one selected', () => {
    render(tabsOf([noteTab('a.md'), CALENDAR_TAB, NEW_TAB, noteTab('gone.md')], 1))
    expect(container.querySelector('[role="tablist"]').getAttribute('aria-label')).toBe(
      'Open pages',
    )
    expect(tabs().map((tab) => tab.textContent)).toEqual([
      '🚀Alpha',
      'Calendar',
      'New tab',
      'Untitled',
    ])
    expect(tabs().map((tab) => tab.getAttribute('aria-selected'))).toEqual([
      'false',
      'true',
      'false',
      'false',
    ])
    // One tab stop, on the active tab.
    expect(tabs().map((tab) => tab.tabIndex)).toEqual([-1, 0, -1, -1])
    expect(tabNamed('Calendar').getAttribute('aria-controls')).toBe('tab-panel')
  })

  it('names the side of each page while both sides show', () => {
    render(tabsOf([noteTab('a.md'), noteTab('server:b.md')], 0), { labelSides: true })
    expect(tabNamed('Beta').textContent).toBe('Beta, on Server')
    expect(tabNamed('Beta').title).toBe('Beta (Server)')
    expect(tabNamed('Alpha').title).toBe('Alpha (Local)')
  })

  it('shows a tab on a click, and closes one from its labelled close button', () => {
    const state = render(tabsOf([noteTab('a.md'), CALENDAR_TAB], 0))
    act(() => tabNamed('Calendar').click())
    expect(handlers.onSelect).toHaveBeenCalledWith(state.tabs[1].id)
    act(() => container.querySelector('button[aria-label="Close Calendar"]').click())
    expect(handlers.onClose).toHaveBeenCalledWith(state.tabs[1].id)
  })

  it('closes a tab on a middle-click, as browsers do', () => {
    const state = render(tabsOf([noteTab('a.md'), CALENDAR_TAB], 0))
    const click = new MouseEvent('auxclick', { button: 1, bubbles: true, cancelable: true })
    act(() => tabNamed('Calendar').dispatchEvent(click))
    expect(handlers.onClose).toHaveBeenCalledWith(state.tabs[1].id)
    expect(handlers.onSelect).not.toHaveBeenCalled()
  })

  it('opens a New tab from +', () => {
    render(tabsOf([noteTab('a.md')], 0))
    act(() => container.querySelector('button[aria-label="New tab"]').click())
    expect(handlers.onNew).toHaveBeenCalledOnce()
  })

  it('shows no tabs until they are restored, keeping its place', () => {
    render(tabsOf([noteTab('a.md')], 0), { ready: false })
    expect(tabs()).toEqual([])
    expect(container.querySelector('[role="tablist"]')).not.toBeNull()
  })
})

describe('TabStrip, from the keyboard', () => {
  it('moves the tab stop with the arrows, round from the ends, and Home and End', () => {
    render(tabsOf([noteTab('a.md'), CALENDAR_TAB, NEW_TAB], 0))
    act(() => tabs()[0].focus())
    press(tabs()[0], { key: 'ArrowRight' })
    expect(document.activeElement).toBe(tabs()[1])
    expect(tabs()[1].tabIndex).toBe(0)
    expect(tabs()[0].tabIndex).toBe(-1)
    press(tabs()[1], { key: 'End' })
    expect(document.activeElement).toBe(tabs()[2])
    press(tabs()[2], { key: 'ArrowRight' })
    expect(document.activeElement).toBe(tabs()[0])
    press(tabs()[0], { key: 'ArrowLeft' })
    expect(document.activeElement).toBe(tabs()[2])
    press(tabs()[2], { key: 'Home' })
    expect(document.activeElement).toBe(tabs()[0])
    // Moving along shows nothing by itself.
    expect(handlers.onSelect).not.toHaveBeenCalled()
  })

  it('closes the focused tab with Delete', () => {
    const state = render(tabsOf([noteTab('a.md'), CALENDAR_TAB], 0))
    act(() => tabs()[1].focus())
    press(tabs()[1], { key: 'Delete' })
    expect(handlers.onClose).toHaveBeenCalledWith(state.tabs[1].id)
  })

  it('hands focus to the active tab once the focused one closes', () => {
    const state = render(tabsOf([noteTab('a.md'), CALENDAR_TAB], 0))
    act(() => tabs()[1].focus())
    press(tabs()[1], { key: 'Delete' })
    render({ ...state, tabs: [state.tabs[0]] })
    expect(document.activeElement).toBe(tabs()[0])
  })

  it('moves the focused tab with Alt+←/→, never past the ends', () => {
    const state = render(tabsOf([noteTab('a.md'), CALENDAR_TAB], 0))
    act(() => tabs()[0].focus())
    press(tabs()[0], { key: 'ArrowRight', altKey: true })
    expect(handlers.onMove).toHaveBeenCalledWith(state.tabs[0].id, 1)
    press(tabs()[0], { key: 'ArrowLeft', altKey: true })
    expect(handlers.onMove).toHaveBeenCalledOnce()
  })
})

describe('TabStrip, dragging', () => {
  const tabBox = (title) => tabNamed(title).parentElement

  it('moves a dragged tab before the tab it is dropped on the left half of', () => {
    const state = render(tabsOf([noteTab('a.md'), CALENDAR_TAB, NEW_TAB], 0))
    drag('dragstart', tabBox('New tab'))
    // jsdom has no layout: every tab is at 0 wide, so a pointer left of 0 is its left half.
    const over = drag('dragover', tabBox('Alpha'), -1)
    expect(over.defaultPrevented).toBe(true)
    expect(tabBox('New tab').className).toContain('opacity-40')
    drag('drop', tabBox('Alpha'), -1)
    expect(handlers.onMove).toHaveBeenCalledWith(state.tabs[2].id, 0)
  })

  it('moves it after the tab it is dropped on the right half of', () => {
    const state = render(tabsOf([noteTab('a.md'), CALENDAR_TAB, NEW_TAB], 0))
    drag('dragstart', tabBox('Alpha'))
    drag('dragover', tabBox('Calendar'), 1)
    drag('drop', tabBox('Calendar'), 1)
    expect(handlers.onMove).toHaveBeenCalledWith(state.tabs[0].id, 1)
  })

  it('ignores other drags, such as a page from the sidebar', () => {
    render(tabsOf([noteTab('a.md'), CALENDAR_TAB], 0))
    const over = drag('dragover', tabBox('Alpha'), -1)
    expect(over.defaultPrevented).toBe(false)
    drag('drop', tabBox('Alpha'))
    expect(handlers.onMove).not.toHaveBeenCalled()
  })
})
