// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { OpNotices, fieldText } from '../OpNotices.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const op = (id, status, extra = {}) => ({
  op_id: id,
  status,
  error: null,
  conflicts: [],
  ...extra,
})
const CONFLICT = op('op-2', 'conflict', {
  conflicts: [
    { field: 'title', base: 'First', mine: 'Mine', theirs: 'Renamed upstream' },
    { field: 'labels', base: ['bug'], mine: [], theirs: ['bug', 'p1'] },
  ],
})

let root, container

const render = (ops, onResolve = vi.fn(), busy = null) => {
  act(() => root.render(<OpNotices ops={ops} busy={busy} onResolve={onResolve} />))
  return onResolve
}
const button = (name) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent === name)

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

describe('OpNotices', () => {
  it('shows nothing once every change reached GitHub', () => {
    render([op('op-1', 'sent')])
    expect(container.textContent).toBe('')
  })

  it('counts changes waiting and says why one failed', () => {
    render([op('a', 'pending'), op('b', 'pending'), op('c', 'failed', { error: 'Validation' })])
    expect(container.textContent).toContain('2 changes are waiting to send to GitHub.')
    expect(container.textContent).toContain('GitHub refused a change: Validation')
  })

  it('sets each conflicting field’s two values side by side, then keeps the one picked', () => {
    const onResolve = render([CONFLICT])
    const section = container.querySelector('section[aria-label="Changed on GitHub too"]')
    expect(section.textContent).toContain('Yours: Mine')
    expect(section.textContent).toContain('GitHub’s: Renamed upstream')
    expect(section.textContent).toContain('Yours: none')
    expect(section.textContent).toContain('GitHub’s: bug, p1')
    act(() => button('Keep theirs').click())
    expect(onResolve).toHaveBeenCalledWith('op-2', 'theirs')
    act(() => button('Keep mine').click())
    expect(onResolve).toHaveBeenLastCalledWith('op-2', 'mine')
  })

  it('waits while the choice is being kept', () => {
    render([CONFLICT], vi.fn(), 'op-2')
    expect(button('Keep mine').disabled).toBe(true)
    expect(button('Keep theirs').disabled).toBe(true)
  })

  it('words a field value plainly', () => {
    expect(fieldText(null)).toBe('none')
    expect(fieldText(['a', 'b'])).toBe('a, b')
    expect(fieldText({ type: 'option', value: 'Done' })).toBe('Done')
  })
})
