// @vitest-environment jsdom
import { StrictMode, act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { PropertyBar, missingProperties, presentProperties } from '../PropertyBar.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container, onChange

function mount(properties) {
  const bar = createElement(PropertyBar, {
    properties,
    shown: ['status', 'tags', 'write_policy'],
    fallbackTitle: 'Plan',
    titleRef: { current: null },
    onChange,
    onSubmitTitle: () => {},
  })
  act(() => root.render(createElement(StrictMode, null, bar)))
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onChange = vi.fn()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const field = (label) => {
  const id = [...container.querySelectorAll('dt span[id]')].find(
    (each) => each.textContent === label,
  ).id
  return container.querySelector(`[aria-haspopup="listbox"][aria-labelledby="${id}"]`)
}
const list = () => document.querySelector('[role="listbox"]')
const options = () => [...list().querySelectorAll('[role="option"]')]
const active = () => document.getElementById(list().getAttribute('aria-activedescendant'))
const key = (element, name) =>
  act(() => element.dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true })))

describe('Optional properties', () => {
  it('counts only properties with a value as present', () => {
    expect(presentProperties({ status: 'x', tags: ['a'], write_policy: '' })).toEqual([
      'status',
      'tags',
    ])
    expect(presentProperties({ tags: [] })).toEqual([])
    expect(presentProperties(null)).toEqual([])
  })

  it('offers what isn’t shown, and nothing for unreadable frontmatter', () => {
    const keys = (list) => list.map(({ key }) => key)
    expect(keys(missingProperties({}, ['status']))).toEqual(['tags', 'write_policy', 'date'])
    // An emptied property still shows, so it isn't offered again.
    expect(keys(missingProperties({ status: '' }, ['status']))).not.toContain('status')
    expect(missingProperties(null, [])).toEqual([])
  })
})

describe('Property menus', () => {
  it('shows only the properties asked for', () => {
    const bar = createElement(PropertyBar, {
      properties: { status: 'review', tags: ['a'] },
      shown: ['status'],
      fallbackTitle: 'Plan',
      titleRef: { current: null },
      onChange,
      onSubmitTitle: () => {},
    })
    act(() => root.render(bar))
    const names = [...container.querySelectorAll('dt')].map((each) => each.textContent)
    expect(names).toEqual(['Status'])
  })

  it('shows the value as a chip, or Empty', () => {
    mount({ status: 'review' })
    expect(field('Status').textContent).toBe('Review')
    expect(field('Agent access').textContent).toBe('Empty')
  })

  it('opens a list with the current value checked and picks one', () => {
    mount({ status: 'review' })
    act(() => field('Status').click())
    expect(field('Status').getAttribute('aria-expanded')).toBe('true')
    expect(document.activeElement).toBe(list())
    expect(options().map((each) => each.textContent.replace('✓', ''))).toEqual([
      'Active',
      'Review',
      'Backlog',
      'Done',
      'Archived',
      'Clear',
    ])
    expect(active().textContent).toContain('Review')
    expect(options()[1].getAttribute('aria-selected')).toBe('true')

    act(() => options()[3].click())
    expect(onChange).toHaveBeenCalledWith('status', 'done')
    expect(list()).toBeNull()
    expect(document.activeElement).toBe(field('Status'))
  })

  it('works from the keyboard, and Clear removes the value', () => {
    mount({ write_policy: 'hybrid' })
    key(field('Agent access'), 'ArrowDown')
    expect(active().textContent).toContain('Can edit')
    expect(active().textContent).toContain('Agents can edit sections')
    key(list(), 'End')
    expect(active().textContent).toBe('Clear')
    key(list(), 'Enter')
    expect(onChange).toHaveBeenCalledWith('write_policy', null)
  })

  it('closes on Escape without changing anything', () => {
    mount({})
    act(() => field('Status').click())
    expect(options().some((each) => each.textContent === 'Clear')).toBe(false)
    key(list(), 'ArrowDown')
    key(list(), 'Escape')
    expect(list()).toBeNull()
    expect(onChange).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(field('Status'))
  })

  it('closes on a click elsewhere', () => {
    mount({})
    act(() => field('Status').click())
    act(() => document.body.dispatchEvent(new Event('pointerdown', { bubbles: true })))
    expect(list()).toBeNull()
  })

  it('keeps a value it does not know, so opening a note never changes it', () => {
    mount({ status: 'someday' })
    expect(field('Status').textContent).toBe('someday')
    act(() => field('Status').click())
    expect(options()[0].textContent).toContain('someday')
    expect(options()[0].getAttribute('aria-selected')).toBe('true')
    key(list(), 'Enter')
    expect(onChange).not.toHaveBeenCalled()
  })
})
