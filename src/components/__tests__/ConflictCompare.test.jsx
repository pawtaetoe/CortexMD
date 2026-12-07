// @vitest-environment jsdom
import { StrictMode, act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ConflictCompare } from '../ConflictCompare.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const HUNKS = [
  [
    { kind: 'same', text: 'Intro' },
    { kind: 'removed', text: 'Their line' },
    { kind: 'added', text: 'My line' },
  ],
]

let root, container, opener, props

const settle = () => act(async () => {})

async function mount(overrides = {}) {
  props = {
    title: 'Launch plan',
    compare: vi.fn(async () => HUNKS),
    keep: vi.fn(async () => {}),
    onClose: vi.fn(() => root.render(null)),
    focusFallback: vi.fn(),
    ...overrides,
  }
  act(() => root.render(createElement(StrictMode, null, createElement(ConflictCompare, props))))
  await settle()
}

beforeEach(() => {
  opener = document.body.appendChild(document.createElement('button'))
  opener.focus()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  opener.remove()
})

const button = (label) =>
  [...container.querySelectorAll('button')].find((b) => b.textContent === label)
const changes = () => container.querySelector('[aria-label="Changes"]')
const alert = () => container.querySelector('[role="alert"]')?.textContent

function press(target, key, init = {}) {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }),
    )
  })
}

describe('ConflictCompare', () => {
  it('names each changed line’s side, with the keyboard on the diff', async () => {
    await mount()
    expect(container.querySelector('[role="dialog"]').textContent).toContain('Launch plan')
    expect(changes().textContent).toContain('Theirs: Their line')
    expect(changes().textContent).toContain('Yours: My line')
    expect(changes().textContent).not.toContain('Theirs: Intro')
    expect(changes().textContent).toContain('Lines marked − (red) are theirs')
    expect(document.activeElement).toBe(changes())
    expect(button('Keep mine').disabled).toBe(false)
    expect(button('Keep theirs').disabled).toBe(false)
  })

  it.each([
    ['Keep mine', 'mine'],
    ['Keep theirs', 'theirs'],
  ])('%s keeps that side', async (label, side) => {
    await mount()
    act(() => button(label).click())
    await settle()
    expect(props.keep).toHaveBeenCalledExactlyOnceWith(side)
  })

  it('holds both choices until the diff loads', async () => {
    await mount({ compare: vi.fn(() => new Promise(() => {})) })
    expect(changes().getAttribute('aria-busy')).toBe('true')
    expect(button('Keep mine').disabled).toBe(true)
    expect(button('Keep theirs').disabled).toBe(true)
  })

  it('offers only Keep theirs when the copy matches the note', async () => {
    await mount({ compare: vi.fn(async () => []) })
    expect(changes().textContent).toContain('Your copy matches the note as it is now.')
    expect(button('Keep mine').disabled).toBe(true)
    expect(button('Keep theirs').disabled).toBe(false)
  })

  it('ignores a second press while a keep runs, keeping focus on the button', async () => {
    let fail
    const keep = vi.fn(
      () =>
        new Promise((_, reject) => {
          fail = () => reject({ code: 'INTERNAL', message: 'Disk full.' })
        }),
    )
    await mount({ keep })
    button('Keep mine').focus()
    act(() => button('Keep mine').click())
    expect(button('Keeping…').getAttribute('aria-disabled')).toBe('true')
    act(() => button('Keep theirs').click())
    press(document.activeElement, 'Escape')
    act(() => container.querySelector('[aria-label="Close compare"]').click())
    expect(keep).toHaveBeenCalledOnce()
    expect(props.onClose).not.toHaveBeenCalled()
    await act(async () => fail())
    expect(alert()).toBe('Couldn’t keep that version. Disk full.')
    expect(document.activeElement).toBe(button('Keep mine'))
  })

  it('compares again when either side changed meanwhile', async () => {
    const keep = vi.fn(async () => {
      throw { code: 'STALE_REV', message: 'stale' }
    })
    await mount({ keep })
    const loads = props.compare.mock.calls.length
    button('Keep mine').focus()
    act(() => button('Keep mine').click())
    await settle()
    expect(props.compare.mock.calls.length).toBe(loads + 1)
    expect(alert()).toMatch(/changed while this was open, so nothing was changed/)
    expect(changes().textContent).toContain('My line')
    expect(container.querySelector('[role="dialog"]').contains(document.activeElement)).toBe(true)
  })

  it('offers a retry when the compare fails', async () => {
    // StrictMode compares twice on mount, so both fail.
    const compare = vi
      .fn()
      .mockRejectedValueOnce({ message: 'Your copy does not exist.' })
      .mockRejectedValueOnce({ message: 'Your copy does not exist.' })
      .mockResolvedValue(HUNKS)
    await mount({ compare })
    expect(alert()).toContain('Couldn’t compare the note with your copy. Your copy does not exist.')
    expect(button('Keep theirs').disabled).toBe(true)
    act(() => button('Retry').click())
    await settle()
    expect(changes().textContent).toContain('My line')
  })

  it('keeps Tab inside and closes on Esc, returning focus', async () => {
    await mount()
    const dialog = container.querySelector('[role="dialog"]')
    for (let step = 0; step < 5; step += 1) press(document.activeElement, 'Tab')
    expect(dialog.contains(document.activeElement)).toBe(true)
    press(document.activeElement, 'Tab', { shiftKey: true })
    expect(dialog.contains(document.activeElement)).toBe(true)
    press(document.activeElement, 'Escape')
    expect(props.onClose).toHaveBeenCalledOnce()
    expect(props.keep).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(opener)
    expect(props.focusFallback).not.toHaveBeenCalled()
  })

  it('closes from its close button without keeping either', async () => {
    await mount()
    act(() => container.querySelector('[aria-label="Close compare"]').click())
    expect(props.onClose).toHaveBeenCalledOnce()
    expect(props.keep).not.toHaveBeenCalled()
  })

  it('hands focus on when the element it came from has gone', async () => {
    await mount()
    opener.remove()
    press(document.activeElement, 'Escape')
    expect(props.onClose).toHaveBeenCalledOnce()
    expect(props.focusFallback).toHaveBeenCalledOnce()
  })
})
