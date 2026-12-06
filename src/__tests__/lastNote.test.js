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
const VAULT = '/home/me/CortexMD'

describe('last note', () => {
  it('reopens the note that was open', () => {
    const storage = memory()
    rememberNote('b/c.md', VAULT, storage)
    expect(noteToReopen(items, VAULT, storage)).toEqual({ path: 'b/c.md', title: 'C' })
  })

  it('keeps each vault’s last note apart', () => {
    const storage = memory()
    rememberNote('a.md', VAULT, storage)
    rememberNote('b/c.md', '/home/me/Work', storage)
    expect(noteToReopen(items, VAULT, storage).path).toBe('a.md')
    expect(noteToReopen(items, '/home/me/Work', storage).path).toBe('b/c.md')
  })

  it('gives the last note kept before vaults could be switched to the first vault only', () => {
    const storage = memory()
    storage.setItem('cortexmd.lastNote', 'a.md')
    expect(noteToReopen(items, VAULT, storage).path).toBe('a.md')
    expect(storage.getItem('cortexmd.lastNote')).toBe(null)
    expect(noteToReopen(items, '/home/me/Work', storage)).toBe(null)
  })

  it('reopens nothing once no note is open, or the note is gone', () => {
    const storage = memory()
    expect(noteToReopen(items, VAULT, storage)).toBe(null)
    rememberNote('gone.md', VAULT, storage)
    expect(noteToReopen(items, VAULT, storage)).toBe(null)
    rememberNote('a.md', VAULT, storage)
    rememberNote(null, VAULT, storage)
    expect(noteToReopen(items, VAULT, storage)).toBe(null)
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
    expect(() => rememberNote('a.md', VAULT, blocked)).not.toThrow()
    expect(noteToReopen(items, VAULT, blocked)).toBe(null)
  })
})
