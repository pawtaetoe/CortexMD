import { describe, expect, it } from 'vitest'
import { importProgressText, importedText } from '../notionImport.js'

describe('importProgressText', () => {
  it('counts pages written of the whole export', () => {
    expect(importProgressText({ done: 120, total: 340 })).toBe(
      'Importing from Notion… 120 of 340 pages',
    )
    expect(importProgressText({ done: 0, total: 1 })).toBe('Importing from Notion… 0 of 1 page')
  })
})

describe('importedText', () => {
  const imported = { page: 'notion-import-2026-12-08.md', pages: 3 }

  it('says how many pages came in', () => {
    expect(importedText({ ...imported, unresolved: 0, unsupported: 0, leftOut: 0 })).toBe(
      'Imported 3 pages from Notion',
    )
  })

  it('points to the report when it lists anything', () => {
    expect(importedText({ ...imported, pages: 1, unresolved: 1, unsupported: 0, leftOut: 0 })).toBe(
      'Imported 1 page from Notion. Its report lists 1 thing to check.',
    )
    expect(importedText({ ...imported, unresolved: 2, unsupported: 1, leftOut: 1 })).toBe(
      'Imported 3 pages from Notion. Its report lists 4 things to check.',
    )
  })
})
