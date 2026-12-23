// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { PageOutline } from '../PageOutline.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const HEADINGS = [
  { level: 2, text: 'Goals', pos: 0 },
  { level: 3, text: 'Hiring', pos: 7 },
  { level: 2, text: 'Risks', pos: 15 },
]

let root, container

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const render = (props) => act(() => root.render(<PageOutline onGo={() => {}} {...props} />))
const entries = () => [...container.querySelectorAll('nav button')]

describe('PageOutline', () => {
  it('lists the headings under “On this page”, the h3 set in', () => {
    render({ headings: HEADINGS })
    const nav = container.querySelector('nav')
    expect(document.getElementById(nav.getAttribute('aria-labelledby')).textContent).toBe(
      'On this page',
    )
    expect(entries().map((entry) => entry.textContent)).toEqual(['Goals', 'Hiring', 'Risks'])
    expect(entries()[1].className).toContain('pl-6')
    expect(entries()[0].className).toContain('pl-2')
  })

  it('shows nothing with no headings', () => {
    render({ headings: [] })
    expect(container.innerHTML).toBe('')
  })

  it('goes to the heading of the entry clicked', () => {
    const onGo = vi.fn()
    render({ headings: HEADINGS, onGo })
    act(() => entries()[2].click())
    expect(onGo).toHaveBeenCalledExactlyOnceWith(2)
  })

  it('makes each entry a button in the Tab order, not an in-page link', () => {
    render({ headings: HEADINGS })
    expect(container.querySelector('a')).toBeNull()
    for (const entry of entries()) {
      expect(entry.type).toBe('button')
      expect(entry.tabIndex).toBe(0)
      entry.focus()
      expect(document.activeElement).toBe(entry)
    }
  })
})
