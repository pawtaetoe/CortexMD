// @vitest-environment jsdom
import { StrictMode, act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { typedIcon } from '../IconPicker.jsx'
import { PropertyBar } from '../PropertyBar.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container, onChange

function mount(properties) {
  const bar = createElement(PropertyBar, {
    properties,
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

const iconButton = () => container.querySelector('[aria-haspopup="dialog"]')
const picker = () => container.querySelector('[role="dialog"]')
const button = (text) =>
  [...picker().querySelectorAll('button')].find((each) => each.textContent === text)
const click = (element) => act(() => element.click())

function type(text) {
  const input = picker().querySelector('input')
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  act(() => {
    setter.call(input, text)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

describe('typedIcon', () => {
  it('takes trimmed short text, as the vault does', () => {
    expect(typedIcon(' 🧠 ')).toBe('🧠')
    expect(typedIcon('👨‍👩‍👧‍👦')).toBe('👨‍👩‍👧‍👦')
    expect(typedIcon('   ')).toBeNull()
    expect(typedIcon('a much longer sentence than any emoji')).toBeNull()
  })
})

describe('Page icon', () => {
  it('offers Add icon and sets a suggested one', () => {
    mount({ title: 'Plan' })
    expect(iconButton().getAttribute('aria-label')).toBe('Add icon')
    click(iconButton())
    expect(iconButton().getAttribute('aria-expanded')).toBe('true')
    expect(button('Remove icon')).toBeUndefined()
    click(button('🧠'))
    expect(onChange).toHaveBeenCalledWith('icon', '🧠')
    expect(picker()).toBeNull()
    expect(document.activeElement).toBe(iconButton())
  })

  it('takes a typed emoji, never blank text', () => {
    mount({ title: 'Plan' })
    click(iconButton())
    const use = button('Use')
    type('  ')
    expect(use.disabled).toBe(true)
    type(' 🦊 ')
    act(() => use.click())
    expect(onChange).toHaveBeenCalledWith('icon', '🦊')
  })

  it('shows the current icon, marks it, and removes it', () => {
    mount({ title: 'Plan', icon: '📚' })
    expect(iconButton().textContent).toBe('📚')
    expect(iconButton().getAttribute('aria-label')).toBe('Change icon')
    click(iconButton())
    expect(button('📚').getAttribute('aria-pressed')).toBe('true')
    click(button('Remove icon'))
    expect(onChange).toHaveBeenCalledWith('icon', null)
  })

  it('closes on Escape, a click elsewhere, or the button again', () => {
    mount({ title: 'Plan' })
    click(iconButton())
    act(() => {
      picker().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    })
    expect(picker()).toBeNull()
    expect(document.activeElement).toBe(iconButton())

    click(iconButton())
    act(() => document.body.dispatchEvent(new Event('pointerdown', { bubbles: true })))
    expect(picker()).toBeNull()

    click(iconButton())
    act(() => iconButton().dispatchEvent(new Event('pointerdown', { bubbles: true })))
    click(iconButton())
    expect(picker()).toBeNull()
    expect(onChange).not.toHaveBeenCalled()
  })
})
