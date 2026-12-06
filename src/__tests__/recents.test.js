import { describe, expect, it } from 'vitest'
import {
  loadRecents,
  recentNotes,
  recentsAfterMoves,
  recentsAfterVisit,
  recentsListed,
  recentsWithout,
  saveRecents,
} from '../recents.js'

function memory() {
  const values = new Map()
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
  }
}

describe('recents', () => {
  it('keeps each vault’s list apart, most recent first', () => {
    const storage = memory()
    saveRecents('/home/me/Notes', ['b.md', 'a.md'], storage)
    expect(loadRecents('/home/me/Notes', storage)).toEqual(['b.md', 'a.md'])
    expect(loadRecents('/home/me/Work', storage)).toEqual([])
  })

  it('reads damaged, overlong or blocked storage safely', () => {
    const storage = memory()
    storage.setItem('cortexmd.recent:/v', '{not json')
    expect(loadRecents('/v', storage)).toEqual([])
    storage.setItem('cortexmd.recent:/v', '{"a": 1}')
    expect(loadRecents('/v', storage)).toEqual([])
    storage.setItem('cortexmd.recent:/v', '[1, "a.md", "a.md", "b.md"]')
    expect(loadRecents('/v', storage)).toEqual(['a.md', 'b.md'])
    storage.setItem('cortexmd.recent:/v', JSON.stringify(['1', '2', '3', '4', '5', '6']))
    expect(loadRecents('/v', storage)).toEqual(['1', '2', '3', '4', '5'])
    const blocked = {
      getItem: () => {
        throw new Error('SecurityError')
      },
      setItem: () => {
        throw new Error('QuotaExceededError')
      },
    }
    expect(loadRecents('/v', blocked)).toEqual([])
    expect(() => saveRecents('/v', ['a.md'], blocked)).not.toThrow()
  })

  // Every page these tests visit is listed.
  const listed = new Set(['a.md', 'b.md', 'c.md', '1.md', '2.md', '3.md', '4.md', '5.md', '6.md'])

  it('adds the page left at the front, never the page now open', () => {
    expect(recentsAfterVisit([], null, 'a.md', listed)).toEqual([])
    expect(recentsAfterVisit([], 'a.md', 'b.md', listed)).toEqual(['a.md'])
    expect(recentsAfterVisit(['a.md'], 'b.md', 'c.md', listed)).toEqual(['b.md', 'a.md'])
  })

  it('moves a page visited again to the front, and drops the one opened', () => {
    expect(recentsAfterVisit(['a.md', 'b.md', 'c.md'], 'c.md', 'a.md', listed)).toEqual([
      'c.md',
      'b.md',
    ])
  })

  it('leaves out a page left after another app deleted or moved it', () => {
    const five = ['1.md', '2.md', '3.md', '4.md', '5.md']
    expect(recentsAfterVisit(five, 'gone.md', 'b.md', listed)).toEqual(five)
  })

  it('keeps 5 pages at most, dropping the oldest', () => {
    const four = ['4.md', '3.md', '2.md', '1.md']
    expect(recentsAfterVisit(four, '5.md', 'x.md', listed)).toEqual(['5.md', ...four])
    const five = ['5.md', ...four]
    expect(recentsAfterVisit(five, '6.md', 'x.md', listed)).toEqual([
      '6.md',
      '5.md',
      '4.md',
      '3.md',
      '2.md',
    ])
  })

  it('follows a page and its sub-pages when they move', () => {
    const moves = [
      { from: 'a.md', to: 'x/a.md' },
      { from: 'a/b.md', to: 'x/a/b.md' },
    ]
    expect(recentsAfterMoves(['a/b.md', 'c.md', 'a.md'], moves)).toEqual([
      'x/a/b.md',
      'c.md',
      'x/a.md',
    ])
  })

  it('drops a binned page with its sub-pages', () => {
    expect(recentsWithout(['a/b.md', 'c.md', 'a.md', 'ab.md'], 'a.md')).toEqual(['c.md', 'ab.md'])
  })

  it('keeps only listed pages, and the same list when all are', () => {
    const recent = ['a.md', 'gone.md', 'b.md']
    expect(recentsListed(recent, new Set(['a.md', 'b.md']))).toEqual(['a.md', 'b.md'])
    expect(recentsListed(recent, new Set(recent))).toBe(recent)
  })

  it('shows listed pages in order, leaving out the page open now', () => {
    const items = [
      { path: 'a.md', title: 'A' },
      { path: 'b.md', title: 'B' },
      { path: 'c.md', title: 'C' },
    ]
    expect(recentNotes(['c.md', 'gone.md', 'a.md', 'b.md'], items, 'a.md')).toEqual([
      items[2],
      items[1],
    ])
    expect(recentNotes(['b.md'], items, null)).toEqual([items[1]])
  })
})
