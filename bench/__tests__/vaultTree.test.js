import { describe, expect, it } from 'vitest'
import { vaultPages } from '../vaultTree.js'

const depth = (item) => item.path.split('/').length

describe('vaultPages', () => {
  const pages = vaultPages(1000)

  it('gives as many pages as asked, each path once', () => {
    expect(pages).toHaveLength(1000)
    expect(new Set(pages.map((item) => item.path)).size).toBe(1000)
  })

  it('puts 1% at the top level and nests the rest at most 5 deep', () => {
    expect(pages.filter((item) => depth(item) === 1)).toHaveLength(10)
    expect(Math.max(...pages.map(depth))).toBe(5)
  })

  it('nests every page under a page listed before it', () => {
    const seen = new Set()
    for (const item of pages) {
      const parent = item.path.replace(/\/[^/]+\.md$/, '.md')
      if (parent !== item.path) expect(seen.has(parent)).toBe(true)
      seen.add(item.path)
    }
  })

  it('keeps at least one top-level page for the smallest vault', () => {
    expect(vaultPages(1)).toEqual([expect.objectContaining({ path: expect.any(String) })])
    expect(depth(vaultPages(1)[0])).toBe(1)
  })

  it('gives the same pages for the same seed, others for another', () => {
    expect(vaultPages(50)).toEqual(vaultPages(50))
    expect(vaultPages(50, 1)).not.toEqual(vaultPages(50))
  })
})
