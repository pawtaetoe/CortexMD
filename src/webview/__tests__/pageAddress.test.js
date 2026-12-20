import { describe, expect, it } from 'vitest'
import { hashFor, pageFor, pathFromHash } from '../pageAddress.js'
import { PageTree } from '../pageTree.js'

const tree = new PageTree({
  rootPath: 'Shared.md',
  pages: [
    { path: 'Shared.md', title: 'Shared', parent: null },
    { path: 'Shared/Plan.md', title: 'Plan', parent: 'Shared.md' },
  ],
})

describe('hashFor and pathFromHash', () => {
  it.each([
    ['plain', 'Shared/Plan.md', '#Shared%2FPlan.md'],
    ['spaces', 'Team notes/Q1 plan.md', '#Team%20notes%2FQ1%20plan.md'],
    ['a hash sign', 'a#b.md', '#a%23b.md'],
    ['a percent sign', '100%.md', '#100%25.md'],
    ['a plus sign', 'C++.md', '#C%2B%2B.md'],
    ['emoji', '🙂/notes.md', '#%F0%9F%99%82%2Fnotes.md'],
    ['nested folders', 'a/b/c/d.md', '#a%2Fb%2Fc%2Fd.md'],
    ['a trailing slash', 'notes/', '#notes%2F'],
  ])('round-trips a path with %s', (_name, path, hash) => {
    expect(hashFor(path)).toBe(hash)
    expect(pathFromHash(hash)).toBe(path)
  })

  it('keeps composed and decomposed accents apart', () => {
    const composed = '\u00fc.md'
    const decomposed = 'u\u0308.md'
    expect(pathFromHash(hashFor(composed))).toBe(composed)
    expect(pathFromHash(hashFor(decomposed))).toBe(decomposed)
    expect(hashFor(composed)).not.toBe(hashFor(decomposed))
  })

  it('reads a hash typed with literal spaces and emoji', () => {
    expect(pathFromHash('#Team notes/🙂.md')).toBe('Team notes/🙂.md')
  })

  it.each([
    ['an empty hash', ''],
    ['a bare hash sign', '#'],
    ['a lone percent sign', '#100%'],
    ['a cut-off UTF-8 sequence', '#%E0%A4'],
  ])('gives null for %s', (_name, hash) => {
    expect(pathFromHash(hash)).toBeNull()
  })
})

describe('pageFor', () => {
  it('opens the page the hash names', () => {
    expect(pageFor('#Shared%2FPlan.md', tree)).toBe('Shared/Plan.md')
  })

  it('opens the shared page when the hash names it', () => {
    expect(pageFor(hashFor('Shared.md'), tree)).toBe('Shared.md')
  })

  it.each([
    ['no hash', ''],
    ['an unknown page', '#Shared%2FGone.md'],
    ['a page with a trailing slash', '#Shared%2FPlan.md%2F'],
    ['a malformed hash', '#%E0%A4'],
  ])('falls back to the shared page for %s', (_name, hash) => {
    expect(pageFor(hash, tree)).toBe('Shared.md')
  })
})
