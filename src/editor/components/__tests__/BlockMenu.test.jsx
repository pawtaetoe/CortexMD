// @vitest-environment jsdom
import { StrictMode, act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { BlockMenu } from '../BlockMenu.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const MENU_SIZE = { width: 256, height: 300 }
const GROUPS = [
  {
    label: 'Turn into',
    items: [
      { id: 'turn:text', label: 'Text', checked: true },
      { id: 'turn:heading1', label: 'Heading 1', checked: false },
    ],
  },
  {
    label: 'Actions',
    items: [
      { id: 'duplicate', label: 'Duplicate' },
      { id: 'up', label: 'Move up', disabled: true },
      { id: 'delete', label: 'Delete' },
    ],
  },
]

let root, container, onRun, onClose

function mount(anchor = { left: 100, top: 100, bottom: 124 }, props = {}) {
  onRun = vi.fn()
  onClose = vi.fn()
  act(() =>
    root.render(
      <StrictMode>
        <BlockMenu groups={GROUPS} anchor={anchor} onRun={onRun} onClose={onClose} {...props} />
      </StrictMode>,
    ),
  )
}

beforeEach(() => {
  window.innerWidth = 1024
  window.innerHeight = 768
  const size = (key) =>
    function () {
      return this.getAttribute('role') === 'menu' ? MENU_SIZE[key] : 0
    }
  vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockImplementation(size('width'))
  vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockImplementation(size('height'))
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.restoreAllMocks()
})

const menu = () => container.querySelector('[role="menu"]')
const label = () => document.activeElement.textContent

function press(key, init = {}) {
  act(() => {
    document.activeElement.dispatchEvent(
      new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }),
    )
  })
}

describe('BlockMenu', () => {
  it('opens below what opened it', () => {
    mount()
    expect(menu().style.top).toBe('128px')
    expect(menu().style.left).toBe('100px')
  })

  it('opens above when there is no room below, and stays inside the window', () => {
    mount({ left: 900, top: 600, bottom: 624 })
    expect(menu().style.top).toBe(`${600 - 4 - 300}px`)
    expect(menu().style.left).toBe(`${1024 - 256 - 8}px`)
  })

  it('moves with arrows, Home and End, wrapping at the ends', () => {
    mount()
    expect(label()).toContain('Text')
    press('ArrowUp')
    expect(label()).toContain('Delete')
    press('ArrowDown')
    expect(label()).toContain('Text')
    press('End')
    expect(label()).toContain('Delete')
    press('Home')
    expect(label()).toContain('Text')
  })

  it('jumps to the next item starting with a typed letter', () => {
    mount()
    press('d')
    expect(label()).toContain('Duplicate')
    press('d')
    expect(label()).toContain('Delete')
  })

  it('filters by a search, keeping focus in the box while arrows move the highlight', () => {
    mount(undefined, { searchable: true })
    const search = container.querySelector('input[type="search"]')
    expect(document.activeElement).toBe(search)
    expect(search.getAttribute('role')).toBe('combobox')
    const list = document.getElementById(search.getAttribute('aria-controls'))
    expect(list.getAttribute('role')).toBe('listbox')
    expect(search.getAttribute('aria-activedescendant')).toBe(
      list.querySelector('[role="option"][aria-selected="true"]').id,
    )
    const type = (value) =>
      act(() => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(search, value)
        search.dispatchEvent(new Event('input', { bubbles: true }))
      })
    type('de')
    const shown = [...container.querySelectorAll('[data-item]')].map((item) => item.textContent)
    expect(shown).toEqual(['Delete'])
    press('d')
    expect(document.activeElement).toBe(search)
    press('Enter')
    expect(onRun).toHaveBeenCalledWith('delete')
    type('nothing')
    expect(container.querySelector('[role="status"]').textContent).toBe('No matching actions')
  })

  it('names what it searches in the box’s hint and its no-match note', () => {
    mount(undefined, { searchable: true, noun: 'pages' })
    const search = container.querySelector('input[type="search"]')
    expect(search.placeholder).toBe('Search pages')
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(search, 'zz')
      search.dispatchEvent(new Event('input', { bubbles: true }))
    })
    expect(container.querySelector('[role="status"]').textContent).toBe('No matching pages')
  })

  it('runs an item with Enter or Space, but not a disabled one', () => {
    mount()
    press('End')
    press('ArrowUp')
    expect(label()).toContain('Move up')
    press('Enter')
    expect(onRun).not.toHaveBeenCalled()
    press('ArrowDown')
    press(' ')
    expect(onRun).toHaveBeenCalledWith('delete')
  })

  it('marks the current type as the checked choice', () => {
    mount()
    const radios = [...container.querySelectorAll('[role="menuitemradio"]')]
    expect(radios.map((radio) => radio.getAttribute('aria-checked'))).toEqual(['true', 'false'])
  })

  it('hands focus back to the text when a scroll or resize closes it', () => {
    mount()
    act(() => document.dispatchEvent(new Event('scroll')))
    act(() => window.dispatchEvent(new Event('resize')))
    expect(onClose.mock.calls).toEqual([[true], [true]])
  })

  it('leaves focus to whatever a click elsewhere focuses', () => {
    mount()
    const field = document.body.appendChild(document.createElement('input'))
    act(() => field.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })))
    expect(onClose).toHaveBeenCalledWith(false)
    field.remove()
  })

  it('closes when focus moves elsewhere without a click', () => {
    mount()
    const field = document.body.appendChild(document.createElement('input'))
    act(() => field.focus())
    expect(onClose).toHaveBeenCalledWith(false)
    field.remove()
  })

  it('closes on Esc or Tab, returning focus', () => {
    mount()
    press('Escape')
    press('Tab')
    expect(onClose.mock.calls).toEqual([[true], [true]])
  })
})
