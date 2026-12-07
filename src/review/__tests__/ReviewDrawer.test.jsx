// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ReviewDrawer } from '../ReviewDrawer.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// jsdom has no layout, so scrolling into view is a no-op.
Element.prototype.scrollIntoView = () => {}

const CARDS = [
  {
    id: 'c2',
    title: '“first”',
    mode: 'comment_only',
    comment: 'Why this?',
    suggestion: null,
    replies: ['Because.'],
  },
  {
    id: 'c1',
    title: '“second”',
    mode: 'suggest',
    comment: 'Shorter.',
    suggestion: { old: 'second', new: '2nd' },
    replies: [],
  },
]

let root, container, props

const settle = () => act(async () => {})

function mount(overrides = {}) {
  props = {
    cards: CARDS,
    active: 'c2',
    onShow: vi.fn(),
    onAccept: vi.fn(async () => {}),
    onDismiss: vi.fn(async () => {}),
    onReply: vi.fn(async () => {}),
    onClose: vi.fn(),
    readOnly: false,
    ...overrides,
  }
  act(() => root.render(<ReviewDrawer {...props} />))
}

const dialog = () => container.querySelector('[role="dialog"]')
const card = (id) => container.querySelector(`[data-review-card="${id}"]`)
const button = (within, label) =>
  [...within.querySelectorAll('button')].find(
    (b) => b.textContent === label || b.getAttribute('aria-label') === label,
  )
const press = (target, key, options = {}) =>
  act(() => {
    target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, ...options }))
  })
const type = (input, text) =>
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, text)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })

function phone(matches) {
  window.matchMedia = vi.fn(() => ({
    matches,
    addEventListener() {},
    removeEventListener() {},
  }))
}

beforeEach(() => {
  phone(false)
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

describe('ReviewDrawer on desktop', () => {
  it('is a labelled dialog listing every card, the shown one focused', () => {
    mount()
    expect(dialog().getAttribute('aria-labelledby')).toBe('review-heading')
    expect(dialog().getAttribute('aria-modal')).toBeNull()
    expect(container.querySelector('#review-heading').textContent).toContain('1 of 2')
    expect(document.activeElement).toBe(card('c2'))
    expect(card('c2').getAttribute('aria-current')).toBe('true')
    expect(card('c1')).not.toBeNull()
  })

  it('shows a comment with its replies, and a suggestion as a marked diff', () => {
    mount()
    expect(card('c2').textContent).toContain('💬Comment')
    expect(card('c2').textContent).toContain('Why this?')
    expect(card('c2').textContent).toContain('You: Because.')
    expect(button(card('c2'), 'Accept Change')).toBeUndefined()
    expect(card('c1').textContent).toContain('✎Suggested change')
    expect(card('c1').textContent).toContain('Replace: second')
    expect(card('c1').querySelector('.line-through').textContent).toBe('second')
    expect(card('c1').querySelector('.underline').textContent).toBe('2nd')
  })

  it('steps with Alt+↓/↑ and the arrows, wrapping around', () => {
    mount()
    press(card('c2'), 'ArrowDown', { altKey: true })
    expect(props.onShow).toHaveBeenLastCalledWith('c1')
    press(card('c2'), 'ArrowUp', { altKey: true })
    expect(props.onShow).toHaveBeenLastCalledWith('c1')
    mount({ active: 'c1' })
    expect(document.activeElement).toBe(card('c1'))
    act(() => button(dialog(), 'Next comment').click())
    expect(props.onShow).toHaveBeenLastCalledWith('c2')
  })

  it('accepts and dismisses through the parent', async () => {
    mount()
    act(() => button(card('c1'), 'Accept Change').click())
    await settle()
    expect(props.onAccept).toHaveBeenCalledExactlyOnceWith('c1')
    act(() => button(card('c2'), 'Dismiss').click())
    await settle()
    expect(props.onDismiss).toHaveBeenCalledExactlyOnceWith('c2')
  })

  it('says why a change failed on its card, keeping focus in the drawer', async () => {
    mount({ onAccept: vi.fn(async () => Promise.reject({ code: 'STALE_REV', message: 'x' })) })
    act(() => button(card('c1'), 'Accept Change').click())
    await settle()
    expect(card('c1').querySelector('[role="alert"]').textContent).toMatch(/^Couldn’t change/)
    expect(card('c2').querySelector('[role="alert"]').textContent).toBe('')
    expect(dialog().contains(document.activeElement)).toBe(true)
  })

  it('sends a reply, trimmed, and clears it once written', async () => {
    mount()
    const input = card('c2').querySelector('input')
    act(() => button(card('c2'), 'Reply').click())
    expect(props.onReply).not.toHaveBeenCalled()
    type(input, '  Fair point. ')
    act(() => button(card('c2'), 'Reply').click())
    await settle()
    expect(props.onReply).toHaveBeenCalledExactlyOnceWith('c2', 'Fair point.')
    expect(input.value).toBe('')
  })

  it('keeps Tab inside and closes on Escape', () => {
    mount()
    const stops = [...dialog().querySelectorAll('button, input')]
    stops.at(-1).focus()
    press(stops.at(-1), 'Tab')
    expect(document.activeElement).toBe(stops[0])
    press(dialog(), 'Escape')
    expect(props.onClose).toHaveBeenCalledOnce()
  })

  it('shows cards without the buttons that change the page in a read-only vault', () => {
    mount({ readOnly: true })
    expect(button(card('c1'), 'Accept Change')).toBeUndefined()
    expect(button(card('c1'), 'Dismiss')).toBeUndefined()
    expect(card('c1').querySelector('input')).toBeNull()
  })
})

describe('ReviewDrawer on a phone', () => {
  beforeEach(() => phone(true))

  it('is a modal bottom sheet with one card at a time', () => {
    mount({ active: 'c1' })
    expect(dialog().getAttribute('aria-modal')).toBe('true')
    expect(dialog().className).toContain('sheet-up-enter')
    expect(card('c2')).toBeNull()
    expect(document.activeElement).toBe(card('c1'))
    expect(container.querySelector('#review-heading').textContent).toContain('2 of 2')
  })

  it('closes on a press outside the sheet', () => {
    mount()
    const backdrop = dialog().parentElement
    act(() => {
      backdrop.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true }))
    })
    expect(props.onClose).toHaveBeenCalledOnce()
  })
})
