import { describe, expect, it } from 'vitest'
import { ancestorKeys, ancestorPages, buildNoteTree } from '../noteTree.js'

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
})

describe('ancestorKeys', () => {
  it('lists the holding pages, outermost first', () => {
    expect(ancestorKeys('a/b/c.md')).toEqual(['a', 'a/b'])
  })

  it('is empty for a top-level page', () => {
    expect(ancestorKeys('a.md')).toEqual([])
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
