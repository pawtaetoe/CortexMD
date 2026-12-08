// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { PageMenu } from '../PageMenu.jsx'

vi.mock('../../vault/vault.js', () => ({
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

// The radio items of the strip named `label`: width first, then font and text size.
const strip = (label = 'Page width') => [
  ...container.querySelectorAll(`[role="group"][aria-label="${label}"] [role="menuitemradio"]`),
]
const key = (name) =>
  act(() =>
    document.activeElement.dispatchEvent(
      new KeyboardEvent('keydown', { key: name, bubbles: true }),
    ),
  )

describe('PageMenu', () => {
  it('shows the page’s font and text size on strips, picking either for this page', () => {
    mount({ font: { style: 'serif', size: 'm' } })
    expect(strip('Font').map((item) => item.textContent)).toEqual(['Sans', 'Serif', 'Mono'])
    expect(strip('Font')[1].getAttribute('aria-checked')).toBe('true')
    expect(strip('Text size').map((item) => item.textContent)).toEqual(['S', 'M', 'L'])
    act(() => strip('Text size')[2].click())
    expect(onRun).toHaveBeenCalledWith('font-size-l')
  })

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

  it('offers only what leaves a read-only vault as it is, saying why', () => {
    mount({ readOnly: true, missing: [{ key: 'tags', label: 'Tags' }] })
    const items = [...container.querySelectorAll('[role="menuitem"]')].map(
      (item) => item.textContent,
    )
    expect(items).toEqual([
      'Copy file path',
      'Copy page contents',
      'Pin to sidebar',
      'Show in file manager',
    ])
    expect(container.querySelector('[aria-label="Add property"]')).toBe(null)
    expect(strip()).toHaveLength(3)
    expect(container.textContent).toContain('open read-only. Update CortexMD to make changes.')
  })

  it('leads with Compare for a conflict copy whose page is listed, and runs it', () => {
    mount({ copyOf: 'plan.md' })
    expect(document.activeElement.textContent).toBe('Compare with original…')
    act(() => document.activeElement.click())
    expect(onRun).toHaveBeenCalledWith('compare')
  })

  it('offers Make into a space… only for a page that can become one', () => {
    const items = () =>
      [...container.querySelectorAll('[role="menuitem"]')].map((item) => item.textContent)
    mount()
    expect(items()).not.toContain('Make into a space…')
    mount({ path: 'server:plan.md', spaceable: true })
    const make = [...container.querySelectorAll('[role="menuitem"]')].find(
      (item) => item.textContent === 'Make into a space…',
    )
    act(() => make.click())
    expect(onRun).toHaveBeenCalledWith('make-space')
  })

  it('says why a space page is read-only', () => {
    mount({ readOnly: true, readOnlyHint: 'You’re a viewer in “Team”.' })
    expect(container.textContent).toContain('You’re a viewer in “Team”.')
    expect(container.textContent).not.toContain('Update CortexMD')
  })

  it('offers no Compare for other pages, or in a read-only vault', () => {
    const items = () =>
      [...container.querySelectorAll('[role="menuitem"]')].map((item) => item.textContent)
    mount()
    expect(items()).not.toContain('Compare with original…')
    mount({ copyOf: 'plan.md', readOnly: true })
    expect(items()).not.toContain('Compare with original…')
  })

  it('has no Add property group when nothing is missing', () => {
    mount()
    expect(container.querySelector('[aria-label="Add property"]')).toBe(null)
  })
})
