// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { PageMenu } from '../PageMenu.jsx'

vi.mock('../../vault.js', () => ({
  pageInfo: vi.fn(() => new Promise(() => {})),
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container, onRun

function mount(props = {}) {
  onRun = vi.fn()
  act(() =>
    root.render(
      <PageMenu
        path="plan.md"
        anchor={{ left: 10, top: 10, bottom: 30 }}
        width="m"
        onRun={onRun}
        onClose={() => {}}
        {...props}
      />,
    ),
  )
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const items = () => [...container.querySelectorAll('[data-item]')]
const strip = () => items().filter((item) => item.getAttribute('role') === 'menuitemradio')
const key = (name) =>
  act(() =>
    document.activeElement.dispatchEvent(
      new KeyboardEvent('keydown', { key: name, bubbles: true }),
    ),
  )

describe('PageMenu', () => {
  it('shows the note width on a strip of S, M and L, with the width in use checked', () => {
    mount()
    expect(strip().map((item) => item.textContent)).toEqual(['S', 'M', 'L'])
    expect(strip().map((item) => item.getAttribute('aria-label'))).toEqual([
      'Small width',
      'Medium width',
      'Large width',
    ])
    expect(strip()[1].getAttribute('aria-checked')).toBe('true')
    act(() => strip()[2].click())
    expect(onRun).toHaveBeenCalledWith('width-l')
  })

  it('opens on its first action and moves along the strip with the arrows beside it', () => {
    mount()
    expect(document.activeElement.textContent).toContain('Copy file path')
    act(() => strip()[0].dispatchEvent(new MouseEvent('mousemove', { bubbles: true, clientX: 1 })))
    key('ArrowRight')
    expect(document.activeElement).toBe(strip()[1])
    key('ArrowRight')
    key('ArrowRight')
    expect(document.activeElement).toBe(strip()[2])
    key('ArrowLeft')
    expect(document.activeElement).toBe(strip()[1])
  })

  it('lists the properties it is given under Add property, and runs the one picked', () => {
    mount({ missing: [{ key: 'tags', label: 'Tags' }] })
    const group = container.querySelector('[role="group"][aria-label="Add property"]')
    expect(group.textContent).toContain('Tags')
    act(() => [...group.querySelectorAll('[data-item]')][0].click())
    expect(onRun).toHaveBeenCalledWith('property-tags')
  })

  it('stays open through a scroll that leaves its button in place', () => {
    const opener = document.body.appendChild(document.createElement('button'))
    opener.getBoundingClientRect = () => ({ left: 10, top: 10, bottom: 30 })
    const onClose = vi.fn()
    mount({ opener, onClose })
    act(() => document.body.dispatchEvent(new Event('scroll')))
    expect(onClose).not.toHaveBeenCalled()
    opener.getBoundingClientRect = () => ({ left: 10, top: -200, bottom: -180 })
    act(() => document.body.dispatchEvent(new Event('scroll')))
    expect(onClose).toHaveBeenCalled()
    opener.remove()
  })

  it('has no Add property group when nothing is missing', () => {
    mount()
    expect(container.querySelector('[aria-label="Add property"]')).toBe(null)
  })
})
