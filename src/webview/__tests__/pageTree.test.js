import { describe, expect, it } from 'vitest'
import { PageTree } from '../pageTree.js'

const ROOT = 'Shared.md'
const root = { path: ROOT, title: 'Shared', parent: null }
const page = (path, title, parent = ROOT) => ({ path, title, parent })
const titlesUnder = (tree, path) => tree.childrenOf(path).map((child) => child.title)

describe('PageTree', () => {
  it('sorts siblings by title, ignoring case and accents', () => {
    const tree = new PageTree({
      rootPath: ROOT,
      pages: [root, page('c.md', 'charlie'), page('b.md', 'Bravo'), page('a.md', 'Ápple')],
    })
    expect(titlesUnder(tree, ROOT)).toEqual(['Ápple', 'Bravo', 'charlie'])
  })

  it('keeps siblings with the same title in the order given', () => {
    const tree = new PageTree({
      rootPath: ROOT,
      pages: [root, page('x/Notes.md', 'Notes'), page('y/Notes.md', 'notes')],
    })
    expect(tree.childrenOf(ROOT).map((child) => child.path)).toEqual(['x/Notes.md', 'y/Notes.md'])
  })

  it('nests pages by parent, with emoji and spaces in paths', () => {
    const tree = new PageTree({
      rootPath: ROOT,
      pages: [
        root,
        page('🙂 ideas.md', '🙂 Ideas'),
        page('🙂 ideas/Q1 plan.md', 'Q1 plan', '🙂 ideas.md'),
        page('🙂 ideas/Q1 plan/Hiring.md', 'Hiring', '🙂 ideas/Q1 plan.md'),
      ],
    })
    expect(titlesUnder(tree, ROOT)).toEqual(['🙂 Ideas'])
    expect(titlesUnder(tree, '🙂 ideas/Q1 plan.md')).toEqual(['Hiring'])
    expect(tree.ancestors('🙂 ideas/Q1 plan/Hiring.md')).toEqual([
      ROOT,
      '🙂 ideas.md',
      '🙂 ideas/Q1 plan.md',
    ])
  })

  it('gives the shared page no ancestors and no listing under itself twice', () => {
    const tree = new PageTree({ rootPath: ROOT, pages: [root, page('a.md', 'A')] })
    expect(tree.ancestors(ROOT)).toEqual([])
    expect(tree.childrenOf(ROOT).map((child) => child.path)).toEqual(['a.md'])
  })

  it('knows nothing of an unknown page', () => {
    const tree = new PageTree({ rootPath: ROOT, pages: [root] })
    expect(tree.has('Gone.md')).toBe(false)
    expect(tree.childrenOf('Gone.md')).toEqual([])
    expect(tree.ancestors('Gone.md')).toEqual([])
  })

  it('lists a page whose parent is missing under the shared page', () => {
    const tree = new PageTree({
      rootPath: ROOT,
      pages: [root, page('Gone/Orphan.md', 'Orphan', 'Gone.md'), page('Loose.md', 'Loose', null)],
    })
    expect(titlesUnder(tree, ROOT)).toEqual(['Loose', 'Orphan'])
    expect(tree.ancestors('Gone/Orphan.md')).toEqual([ROOT])
  })

  it('ends the ancestor walk on a cycle', () => {
    const tree = new PageTree({
      rootPath: ROOT,
      pages: [root, page('a.md', 'A', 'b.md'), page('b.md', 'B', 'a.md')],
    })
    expect(tree.ancestors('a.md')).toEqual(['a.md', 'b.md'])
  })
})
