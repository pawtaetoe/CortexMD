// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { BlockIcon } from '../BlockIcon.jsx'
import { SLASH_ITEMS } from '../slashCommands.js'

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

describe('BlockIcon', () => {
  it('has a picture for every block the slash menu offers, hidden from screen readers', () => {
    for (const item of SLASH_ITEMS) {
      act(() => root.render(<BlockIcon id={item.id} />))
      const icon = container.firstElementChild
      expect(icon, item.id).not.toBeNull()
      expect(icon.getAttribute('aria-hidden'), item.id).toBe('true')
    }
  })

  it('shows nothing for an unknown block', () => {
    act(() => root.render(<BlockIcon id="nope" />))
    expect(container.firstElementChild).toBeNull()
  })
})
