// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ConfirmSheet } from '../ConfirmSheet.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container, trigger, onConfirm, onClose

// The sheet as opened from `trigger`, which holds focus until then.
function open(props = {}) {
  trigger.focus()
  act(() =>
    root.render(
      <ConfirmSheet
        title="Remove alice from o/app?"
        effect="alice loses access to o/app at once."
        confirmLabel="Remove"
        onConfirm={onConfirm}
        onClose={onClose}
        {...props}
      />,
    ),
  )
}

beforeEach(() => {
  trigger = document.body.appendChild(document.createElement('button'))
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onConfirm = vi.fn(async () => {})
  onClose = vi.fn()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  trigger.remove()
})

const dialog = () => container.querySelector('[role="alertdialog"]')
const button = (name) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent === name)
const confirmButton = () => container.querySelector('button[type="submit"]')
const submit = () => act(async () => dialog().dispatchEvent(new Event('submit', { bubbles: true })))
const key = (name, shiftKey = false) =>
  act(() => {
    document.activeElement.dispatchEvent(
      new KeyboardEvent('keydown', { key: name, shiftKey, bubbles: true }),
    )
  })
function type(value) {
  const input = container.querySelector('input')
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  act(() => {
    setter.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

describe('ConfirmSheet', () => {
  it('names the target and the effect, as a modal dialog focused on Cancel', () => {
    open()
    expect(dialog().getAttribute('aria-modal')).toBe('true')
    expect(document.getElementById(dialog().getAttribute('aria-labelledby')).textContent).toBe(
      'Remove alice from o/app?',
    )
    expect(document.getElementById(dialog().getAttribute('aria-describedby')).textContent).toBe(
      'alice loses access to o/app at once.',
    )
    expect(document.activeElement).toBe(button('Cancel'))
  })

  it('does it, then closes and gives focus back to what opened it', async () => {
    open()
    await submit()
    expect(onConfirm).toHaveBeenCalledOnce()
    expect(onClose).toHaveBeenCalledOnce()
    expect(document.activeElement).toBe(trigger)
  })

  it('cancels on Escape, doing nothing, focus back on the trigger', () => {
    open()
    key('Escape')
    expect(onConfirm).not.toHaveBeenCalled()
    expect(onClose).toHaveBeenCalledOnce()
    expect(document.activeElement).toBe(trigger)
  })

  it('keeps Tab inside, wrapping at both ends', () => {
    open()
    key('Tab', true)
    expect(document.activeElement).toBe(confirmButton())
    key('Tab')
    expect(document.activeElement).toBe(button('Cancel'))
  })

  it('stays open saying why when it fails', async () => {
    onConfirm.mockRejectedValue({ code: 'INTERNAL', message: 'GitHub can’t be reached.' })
    open()
    await submit()
    expect(onClose).not.toHaveBeenCalled()
    expect(container.querySelector('[role="alert"]').textContent).toBe('GitHub can’t be reached.')
  })

  it('works only once the name is typed exactly, when asked for', async () => {
    open({ typeToConfirm: 'o/app', confirmLabel: 'Make public' })
    expect(document.activeElement).toBe(container.querySelector('input'))
    expect(confirmButton().getAttribute('aria-disabled')).toBe('true')
    await submit()
    expect(onConfirm).not.toHaveBeenCalled()
    type('o/ap')
    await submit()
    expect(onConfirm).not.toHaveBeenCalled()
    type('O/APP')
    await submit()
    expect(onConfirm).not.toHaveBeenCalled()
    type('o/app')
    expect(confirmButton().getAttribute('aria-disabled')).toBeNull()
    await submit()
    expect(onConfirm).toHaveBeenCalledOnce()
  })
})
