// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from 'vitest'
import { selectedPassage } from '../useSelectedPassage.js'

let root

// A selection of `text` inside `root`, as document.getSelection() gives it.
const selecting = (text, within = root) => ({
  isCollapsed: false,
  rangeCount: 1,
  toString: () => text,
  getRangeAt: () => ({ commonAncestorContainer: within, getBoundingClientRect: () => 'rect' }),
})

beforeEach(() => {
  root = document.createElement('div')
  document.body.replaceChildren(root)
})

describe('selectedPassage', () => {
  it('offers a passage within one paragraph, trimmed', () => {
    expect(selectedPassage(selecting('  the plan '), root)).toEqual({
      text: 'the plan',
      rect: 'rect',
      problem: null,
    })
  })

  it('refuses a passage across lines', () => {
    expect(selectedPassage(selecting('one\ntwo'), root)).toEqual({
      text: null,
      rect: 'rect',
      problem: 'Select text within one paragraph to comment.',
    })
  })

  it('offers a passage of exactly 5,000 characters', () => {
    expect(selectedPassage(selecting('a'.repeat(5000)), root).text).toHaveLength(5000)
  })

  it('refuses a passage of 5,001 characters', () => {
    expect(selectedPassage(selecting('a'.repeat(5001)), root)).toEqual({
      text: null,
      rect: 'rect',
      problem: 'Select at most 5,000 characters to comment.',
    })
  })

  it('counts characters, not UTF-16 units', () => {
    expect(selectedPassage(selecting('😀'.repeat(5000)), root).text).toBe('😀'.repeat(5000))
    expect(selectedPassage(selecting('😀'.repeat(5001)), root).text).toBeNull()
  })

  it('ignores no selection, a blank one and one outside the page', () => {
    expect(selectedPassage(null, root)).toBeNull()
    expect(selectedPassage({ ...selecting('x'), isCollapsed: true }, root)).toBeNull()
    expect(selectedPassage(selecting('   '), root)).toBeNull()
    expect(selectedPassage(selecting('x', document.createElement('p')), root)).toBeNull()
  })
})
