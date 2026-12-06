// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { noteSource, showView } from '../viewTransition.js'

const root = document.documentElement
let source, reduced, finish

beforeEach(() => {
  source = document.body.appendChild(document.createElement('button'))
  source.setAttribute('data-note-link', 'plan/a "b".md')
  reduced = false
  window.matchMedia = vi.fn(() => ({ matches: reduced }))
})

afterEach(() => {
  source.remove()
  delete document.startViewTransition
})

// A stand-in API that records the classes and source mark at each step.
function fakeTransitions() {
  const seen = {}
  document.startViewTransition = vi.fn((update) => {
    seen.before = { classes: [...root.classList], marked: source.hasAttribute('data-morph-from') }
    update()
    seen.after = { classes: [...root.classList], marked: source.hasAttribute('data-morph-from') }
    return {
      finished: new Promise((resolve) => {
        finish = resolve
      }),
    }
  })
  return seen
}

describe('showView', () => {
  it('just updates without the View Transitions API', () => {
    const update = vi.fn()
    showView(update, source)
    expect(update).toHaveBeenCalledOnce()
    expect(source.hasAttribute('data-morph-from')).toBe(false)
    expect(root.classList.contains('view-transition')).toBe(false)
  })

  it('just updates on WebKitGTK, whose transitions stutter', () => {
    const agent = vi
      .spyOn(navigator, 'userAgent', 'get')
      .mockReturnValue(
        'Mozilla/5.0 (X11; Ubuntu; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15',
      )
    try {
      fakeTransitions()
      const update = vi.fn()
      showView(update, source)
      expect(update).toHaveBeenCalledOnce()
      expect(document.startViewTransition).not.toHaveBeenCalled()
    } finally {
      agent.mockRestore()
    }
  })

  it('morphs the clicked row into the new title, never naming both at once', async () => {
    const seen = fakeTransitions()
    const update = vi.fn()
    showView(update, source)
    expect(update).toHaveBeenCalledOnce()
    expect(seen.before).toEqual({ classes: ['view-transition'], marked: true })
    expect(seen.after).toEqual({ classes: ['view-transition', 'morph-to-title'], marked: false })
    finish()
    await Promise.resolve()
    await Promise.resolve()
    expect([...root.classList]).toEqual([])
  })

  it('only crossfades with reduced motion or nothing clicked', async () => {
    reduced = true
    const seen = fakeTransitions()
    showView(vi.fn(), source)
    expect(seen.before.marked).toBe(false)
    expect(seen.after.classes).toEqual(['view-transition'])
    finish()
    await Promise.resolve()
    await Promise.resolve()

    reduced = false
    showView(vi.fn())
    expect(seen.after.classes).toEqual(['view-transition'])
  })
})

describe('noteSource', () => {
  it('finds the element linking to a path, quotes and all', () => {
    expect(noteSource('plan/a "b".md')).toBe(source)
    expect(noteSource('other.md')).toBeNull()
  })
})
