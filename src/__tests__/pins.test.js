import { describe, expect, it } from 'vitest'
import { loadPins, pinnedNotes, pinsAfterMoves, savePins, togglePin } from '../pins.js'

function memory() {
  const values = new Map()
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
  }
}

describe('pins', () => {
  it('keeps each vault’s pins apart, in the order pinned', () => {
    const storage = memory()
    savePins('/home/me/Notes', ['b.md', 'a.md'], storage)
    expect(loadPins('/home/me/Notes', storage)).toEqual(['b.md', 'a.md'])
    expect(loadPins('/home/me/Work', storage)).toEqual([])
  })

  it('reads damaged or blocked storage as no pins', () => {
    const storage = memory()
    storage.setItem('cortexmd.pins:/v', '{not json')
    expect(loadPins('/v', storage)).toEqual([])
    storage.setItem('cortexmd.pins:/v', '[1, "a.md"]')
    expect(loadPins('/v', storage)).toEqual(['a.md'])
    const blocked = {
      getItem: () => {
        throw new Error('SecurityError')
      },
      setItem: () => {
        throw new Error('QuotaExceededError')
      },
    }
    expect(loadPins('/v', blocked)).toEqual([])
    expect(() => savePins('/v', ['a.md'], blocked)).not.toThrow()
  })

  it('pins at the end and unpins', () => {
    expect(togglePin(['a.md'], 'b.md')).toEqual(['a.md', 'b.md'])
    expect(togglePin(['a.md', 'b.md'], 'a.md')).toEqual(['b.md'])
  })

  it('follows a pinned page and its sub-pages when they move', () => {
    const moves = [
      { from: 'a.md', to: 'x/a.md' },
      { from: 'a/b.md', to: 'x/a/b.md' },
    ]
    expect(pinsAfterMoves(['a/b.md', 'c.md'], moves)).toEqual(['x/a/b.md', 'c.md'])
  })

  it('shows only pinned pages that are listed', () => {
    const items = [
      { path: 'a.md', title: 'A' },
      { path: 'b.md', title: 'B' },
    ]
    expect(pinnedNotes(['b.md', 'binned.md', 'a.md'], items)).toEqual([items[1], items[0]])
  })
})
