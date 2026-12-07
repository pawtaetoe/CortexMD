import { describe, expect, it } from 'vitest'
import { linkTarget, linkTitle, linkedPath, pagePickerItems } from '../../editor/pageLinks.js'
import { linkSpot } from '../../editor/extensions/linkJump.js'
import { ancestorPages, buildNoteTree } from '../../pages/noteTree.js'
import { canMoveTo } from '../../pages/pageMoves.js'
import { paletteOptions } from '../../panels/palette.js'
import { searchDetail } from '../../panels/search.js'
import { attachmentOf, onSide, plainPath, sideOf } from '../sides.js'

// Pages on two sides (docs/02 §4): Server pages are named `server:` + their vault path.

describe('page sides', () => {
  it('reads and names a page’s side', () => {
    expect(sideOf('server:a/b.md')).toBe('server')
    expect(sideOf('a/b.md')).toBe('local')
    expect(sideOf(null)).toBe('local')
    expect(plainPath('server:a/b.md')).toBe('a/b.md')
    expect(plainPath('a/b.md')).toBe('a/b.md')
    expect(onSide('server', 'a.md')).toBe('server:a.md')
    expect(onSide('local', 'a.md')).toBe('a.md')
    expect(attachmentOf('server:a.md', 'x.png')).toBe('server:x.png')
    expect(attachmentOf('a.md', 'x.png')).toBe('x.png')
  })
})

describe('links across sides', () => {
  const titles = new Map([
    ['plan.md', 'Local plan'],
    ['server:plan.md', 'Server plan'],
    ['server:only.md', 'Only on Server'],
    ['mine.md', 'Only on Local'],
  ])

  it('writes links without the side', () => {
    expect(linkTarget('server:a/plan.md')).toBe('a/plan')
  })

  it('opens a page on its own side first, then on the other', () => {
    expect(linkedPath('plan', titles, 'server:x.md')).toBe('server:plan.md')
    expect(linkedPath('plan', titles, 'x.md')).toBe('plan.md')
    expect(linkedPath('only', titles, 'x.md')).toBe('server:only.md')
    expect(linkedPath('mine', titles, 'server:x.md')).toBe('mine.md')
    // Missing on both: its own side, where it would be made.
    expect(linkedPath('later', titles, 'server:x.md')).toBe('server:later.md')
    expect(linkTitle('only', titles, 'x.md')).toBe('Only on Server')
    expect(linkTitle('a/later', titles, 'server:x.md')).toBe('later')
  })

  it('finds a link to a Server page by its plain target', () => {
    const doc = {
      descendants: (visit) => visit({ type: { name: 'wikilink' }, attrs: { target: 'plan' } }, 3),
      resolve: () => ({ before: () => 2 }),
    }
    expect(linkSpot(doc, 'server:plan.md', '')).toEqual({ caret: 3, block: 2 })
  })

  it('hints a Server page in the page picker', () => {
    const items = pagePickerItems('', [{ path: 'server:plan.md', title: 'Plan' }], 'x.md')
    expect(items[0].hint).toBe('Server · plan')
  })
})

describe('trees and moves across sides', () => {
  it('names a top-level Server folder without its side', () => {
    const [folder] = buildNoteTree([{ path: 'server:notes/a.md', title: 'A' }])
    expect(folder).toMatchObject({ key: 'server:notes', path: null, title: 'notes' })
    expect(ancestorPages('server:notes/a.md', new Map())).toEqual([{ path: null, title: 'notes' }])
  })

  it('moves a page to the other side’s top level, never to its own again', () => {
    expect(canMoveTo('a.md', null)).toBe(false)
    expect(canMoveTo('a.md', null, 'local')).toBe(false)
    expect(canMoveTo('a.md', null, 'server')).toBe(true)
    expect(canMoveTo('server:a.md', null, 'local')).toBe(true)
    expect(canMoveTo('a.md', 'server:b.md')).toBe(true)
    // A Server page and a Local page at the same path are different pages.
    expect(canMoveTo('a.md', 'server:a.md')).toBe(true)
    expect(canMoveTo('server:a.md', 'server:a/b.md')).toBe(false)
  })
})

describe('labelled results', () => {
  const hit = (path) => ({ path, title: 'Plan', snippet: 'the plan', attachment: null })

  it('labels search results with their side only while there are two', () => {
    expect(searchDetail(hit('server:plan.md'), true)).toBe('Server · the plan')
    expect(searchDetail(hit('plan.md'), true)).toBe('Local · the plan')
    expect(searchDetail(hit('plan.md'))).toBe('the plan')
  })

  it('labels palette pages, recent and found, with their side', () => {
    const titles = new Map([
      ['server:plan.md', 'Plan'],
      ['plan.md', 'Plan'],
    ])
    const options = paletteOptions(
      [hit('server:plan.md')],
      [{ path: 'plan.md', title: 'Plan' }],
      [],
      titles,
      true,
    )
    expect(options.map((option) => option.side)).toEqual(['Local', 'Server'])
    const plain = paletteOptions([hit('plan.md')], [], [], titles)
    expect(plain[0].side).toBeNull()
  })
})
