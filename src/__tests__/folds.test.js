import { describe, expect, it } from 'vitest'
import { foldsWith, loadFolds, saveFolds } from '../folds.js'

function memoryStorage(initial = {}) {
  const data = { ...initial }
  return {
    getItem: (key) => data[key] ?? null,
    setItem: (key, value) => {
      data[key] = value
    },
  }
}

describe('heading folds on the device', () => {
  it('are kept per vault', () => {
    const storage = memoryStorage()
    saveFolds('/a', { 'p.md': ['2:0:Plan'] }, storage)
    expect(loadFolds('/a', storage)).toEqual({ 'p.md': ['2:0:Plan'] })
    expect(loadFolds('/b', storage)).toEqual({})
  })

  it('drop stored values that are not lists of keys', () => {
    const storage = memoryStorage({
      'cortexmd.folds:/a': '{"p.md":["1:0:A",3],"q.md":"1:0:B","r.md":[]}',
    })
    expect(loadFolds('/a', storage)).toEqual({ 'p.md': ['1:0:A'] })
    expect(loadFolds('/b', memoryStorage({ 'cortexmd.folds:/b': '{oops' }))).toEqual({})
  })

  it('set a page’s keys, dropping the page once none are folded', () => {
    const pages = foldsWith({ 'q.md': ['1:0:B'] }, 'p.md', ['1:0:A'])
    expect(pages).toEqual({ 'q.md': ['1:0:B'], 'p.md': ['1:0:A'] })
    expect(foldsWith(pages, 'p.md', [])).toEqual({ 'q.md': ['1:0:B'] })
  })
})
