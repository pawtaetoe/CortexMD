import { describe, expect, it } from 'vitest'
import { noteToReopen, rememberNote } from '../lastNote.js'

// A Storage stand-in, so each test starts empty.
function memory() {
  const values = new Map()
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => values.delete(key),
  }
}

const items = [
  { path: 'a.md', title: 'A' },
  { path: 'b/c.md', title: 'C' },
]

describe('last note', () => {
  it('reopens the note that was open', () => {
    const storage = memory()
    rememberNote('b/c.md', storage)
    expect(noteToReopen(items, storage)).toEqual({ path: 'b/c.md', title: 'C' })
  })

  it('reopens nothing once no note is open, or the note is gone', () => {
    const storage = memory()
    expect(noteToReopen(items, storage)).toBe(null)
    rememberNote('gone.md', storage)
    expect(noteToReopen(items, storage)).toBe(null)
    rememberNote('a.md', storage)
    rememberNote(null, storage)
    expect(noteToReopen(items, storage)).toBe(null)
  })

  it('starts without a note when storage is blocked', () => {
    const blocked = {
      getItem: () => {
        throw new Error('SecurityError')
      },
      setItem: () => {
        throw new Error('QuotaExceededError')
      },
    }
    expect(() => rememberNote('a.md', blocked)).not.toThrow()
    expect(noteToReopen(items, blocked)).toBe(null)
  })
})
