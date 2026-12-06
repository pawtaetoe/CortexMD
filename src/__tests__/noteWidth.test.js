import { describe, expect, it } from 'vitest'
import { loadNoteWidth, noteWidthSize, saveNoteWidth } from '../noteWidth.js'

function memory() {
  const values = new Map()
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
  }
}

describe('note width', () => {
  it('starts at Medium and keeps the width picked', () => {
    const storage = memory()
    expect(loadNoteWidth(storage)).toBe('m')
    saveNoteWidth('l', storage)
    expect(loadNoteWidth(storage)).toBe('l')
  })

  it('reads an unknown or blocked width as Medium', () => {
    const storage = memory()
    storage.setItem('cortexmd.noteWidth', 'huge')
    expect(loadNoteWidth(storage)).toBe('m')
    const blocked = {
      getItem: () => {
        throw new Error('SecurityError')
      },
      setItem: () => {
        throw new Error('QuotaExceededError')
      },
    }
    expect(loadNoteWidth(blocked)).toBe('m')
    expect(() => saveNoteWidth('s', blocked)).not.toThrow()
  })

  it('grows from Small, the old width, to Large', () => {
    expect(noteWidthSize('s')).toBe('45rem')
    expect(parseFloat(noteWidthSize('m'))).toBeGreaterThan(45)
    expect(parseFloat(noteWidthSize('l'))).toBeGreaterThan(parseFloat(noteWidthSize('m')))
  })
})
