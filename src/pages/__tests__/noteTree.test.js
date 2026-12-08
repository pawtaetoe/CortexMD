import { describe, expect, it } from 'vitest'
import { ancestorKeys, ancestorPages, buildNoteTree, childPages, shareNodes } from '../noteTree.js'

const note = (path, title) => ({ path, title })
// `title` per node, with children nested, for readable expectations.
const shape = (nodes) =>
  nodes.map((node) => (node.children.length ? { [node.title]: shape(node.children) } : node.title))

describe('buildNoteTree', () => {
  it('is empty for no notes', () => {
    expect(buildNoteTree([])).toEqual([])
  })

  it('nests each page under the page that owns its folder, at any depth', () => {
    const tree = buildNoteTree([
      note('cortex/sync/merge.md', 'Merge'),
      note('cortex.md', 'Cortex'),
      note('cortex/sync.md', 'Sync'),
    ])
    expect(shape(tree)).toEqual([{ Cortex: [{ Sync: ['Merge'] }] }])
    expect(tree[0]).toMatchObject({ key: 'cortex', path: 'cortex.md' })
  })

  it('shows a folder with no page of its own as a group named after it', () => {
    const tree = buildNoteTree([note('meetings/standup.md', 'Standup')])
    expect(shape(tree)).toEqual([{ meetings: ['Standup'] }])
    expect(tree[0].path).toBeNull()
  })

  it('sorts siblings by title, ignoring case and reading numbers as numbers', () => {
    const tree = buildNoteTree([
      note('b.md', 'beta'),
      note('c.md', 'Week 10'),
      note('a.md', 'Alpha'),
      note('d.md', 'Week 9'),
    ])
    expect(shape(tree)).toEqual(['Alpha', 'beta', 'Week 9', 'Week 10'])
  })

  it('keeps what a conflict copy was kept from, and null for other pages and folders', () => {
    const conflict = { original: 'plan.md' }
    const tree = buildNoteTree([
      note('plan.md', 'Plan'),
      { ...note('plan.conflict-d.md', 'Plan'), conflict },
      note('meetings/standup.md', 'Standup'),
    ])
    expect(tree.map((node) => [node.key, node.conflict])).toEqual([
      ['meetings', null],
      ['plan', null],
      ['plan.conflict-d', conflict],
    ])
  })
})

describe('shareNodes', () => {
  const PAGES = [
    note('a.md', 'A'),
    note('a/b.md', 'B'),
    note('a/c.md', 'C'),
    note('d.md', 'D'),
    note('d/e.md', 'E'),
  ]
  const before = buildNoteTree(PAGES)
  const after = (pages) => shareNodes(before, buildNoteTree(pages))

  it('keeps the tree before when the list reads the same', () => {
    expect(after(PAGES.map((page) => ({ ...page })))).toBe(before)
  })

  it('makes new the changed row and the rows holding it, keeping the rest', () => {
    const tree = after(
      PAGES.map((page) => (page.path === 'a/c.md' ? { ...page, icon: '⭐' } : page)),
    )
    expect(tree).not.toBe(before)
    expect(tree[0]).not.toBe(before[0])
    expect(tree[0].children[0]).toBe(before[0].children[0])
    expect(tree[0].children[1]).toMatchObject({ path: 'a/c.md', icon: '⭐' })
    expect(tree[1]).toBe(before[1])
  })

  it('takes a renamed row in its new place, keeping its sub-pages', () => {
    const tree = after(PAGES.map((page) => (page.path === 'd.md' ? { ...page, title: '0' } : page)))
    expect(shape(tree)).toEqual([{ 0: ['E'] }, { A: ['B', 'C'] }])
    expect(tree[0].children[0]).toBe(before[1].children[0])
    expect(tree[1]).toBe(before[0])
  })

  it('makes new a row whose conflict copy now points elsewhere', () => {
    const copy = (original) => [note('a.md', 'A'), { ...note('x.md', 'X'), conflict: { original } }]
    const kept = buildNoteTree(copy('a.md'))
    expect(shareNodes(kept, buildNoteTree(copy('a.md')))).toBe(kept)
    expect(shareNodes(kept, buildNoteTree(copy(null)))[1]).not.toBe(kept[1])
  })

  it('takes added and removed rows', () => {
    expect(shape(after([...PAGES, note('a/b/f.md', 'F')]))).toEqual([
      { A: [{ B: ['F'] }, 'C'] },
      { D: ['E'] },
    ])
    const tree = after(PAGES.filter((page) => page.path !== 'd/e.md'))
    expect(shape(tree)).toEqual([{ A: ['B', 'C'] }, 'D'])
    expect(tree[0]).toBe(before[0])
  })

  it('takes a tree with nothing before it whole', () => {
    const tree = buildNoteTree(PAGES)
    expect(shareNodes([], tree)).toEqual(tree)
  })
})

describe('ancestorKeys', () => {
  it('lists the holding pages, outermost first', () => {
    expect(ancestorKeys('a/b/c.md')).toEqual(['a', 'a/b'])
  })

  it('is empty for a top-level page', () => {
    expect(ancestorKeys('a.md')).toEqual([])
  })
})

describe('childPages', () => {
  const titles = new Map([
    ['zen.md', 'Zen'],
    ['area.md', 'area'],
    ['area/week-10.md', 'Week 10'],
    ['area/week-9.md', 'Week 9'],
    ['area/week-9/notes.md', 'Notes'],
    ['area/drafts/idea.md', 'Idea'],
    ['meetings/standup.md', 'Standup'],
  ])

  it('lists the top-level pages for an empty key, in sidebar order', () => {
    expect(childPages('', titles)).toEqual([
      { path: 'area.md', title: 'area' },
      { path: 'zen.md', title: 'Zen' },
    ])
  })

  it('lists only the pages directly inside a page, leaving out folders with no page', () => {
    expect(childPages('area', titles)).toEqual([
      { path: 'area/week-9.md', title: 'Week 9' },
      { path: 'area/week-10.md', title: 'Week 10' },
    ])
  })

  it('lists the pages in a folder with no page of its own', () => {
    expect(childPages('meetings', titles)).toEqual([
      { path: 'meetings/standup.md', title: 'Standup' },
    ])
  })

  it('is empty for a page with nothing inside it', () => {
    expect(childPages('zen', titles)).toEqual([])
  })

  it('is empty for a key no note sits under', () => {
    expect(childPages('missing/deeper', titles)).toEqual([])
  })
})

describe('ancestorPages', () => {
  const titles = new Map([
    ['projects.md', 'Projects'],
    ['projects/cortex.md', 'CortexMD'],
  ])

  it('titles each holding page, outermost first', () => {
    expect(ancestorPages('projects/cortex/plan.md', titles)).toEqual([
      { path: 'projects.md', title: 'Projects' },
      { path: 'projects/cortex.md', title: 'CortexMD' },
    ])
  })

  it('names a folder with no page of its own after it, with no path', () => {
    expect(ancestorPages('meetings/2026/standup.md', titles)).toEqual([
      { path: null, title: 'meetings' },
      { path: null, title: '2026' },
    ])
  })

  it('is empty for a top-level page', () => {
    expect(ancestorPages('plan.md', titles)).toEqual([])
  })
})
