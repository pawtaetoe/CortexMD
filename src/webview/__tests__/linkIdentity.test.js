import { describe, expect, it } from 'vitest'
import { LinkIdentity } from '../linkIdentity.js'

class MemoryStorage {
  items = new Map()
  getItem = (key) => this.items.get(key) ?? null
  setItem = (key, value) => this.items.set(key, String(value))
}

describe('LinkIdentity', () => {
  it('has no name before one was given', () => {
    expect(new LinkIdentity('a', new MemoryStorage()).displayName).toBeNull()
  })

  it('makes one 128-bit hex author key per link and keeps it', () => {
    const storage = new MemoryStorage()
    const key = new LinkIdentity('a', storage).authorKey()
    expect(key).toMatch(/^[0-9a-f]{32}$/)
    expect(new LinkIdentity('a', storage).authorKey()).toBe(key)
    expect(new LinkIdentity('b', storage).authorKey()).not.toBe(key)
  })

  it('keeps only the name and key, under the link', () => {
    const storage = new MemoryStorage()
    const identity = new LinkIdentity('q4-plan-k7Hq2mXa9P', storage)
    identity.rememberName('  Bob ')
    const key = identity.authorKey()
    expect([...storage.items.keys()]).toEqual(['cortexmd-link:q4-plan-k7Hq2mXa9P'])
    expect(JSON.parse(storage.items.get('cortexmd-link:q4-plan-k7Hq2mXa9P'))).toEqual({
      displayName: 'Bob',
      authorKey: key,
    })
  })

  it('remembers choosing no name, so it is not asked again', () => {
    const identity = new LinkIdentity('a', new MemoryStorage())
    identity.rememberName('')
    expect(identity.displayName).toBe('')
  })

  it('has no saved key until one was made', () => {
    const identity = new LinkIdentity('a', new MemoryStorage())
    expect(identity.savedAuthorKey).toBeNull()
    const key = identity.authorKey()
    expect(identity.savedAuthorKey).toBe(key)
  })

  it('uses the key another tab made since, rather than replacing it', () => {
    const storage = new MemoryStorage()
    const tab = new LinkIdentity('a', storage)
    tab.rememberName('Bob')
    const key = new LinkIdentity('a', storage).authorKey()
    expect(tab.authorKey()).toBe(key)
    tab.rememberName('Rob')
    expect(new LinkIdentity('a', storage).authorKey()).toBe(key)
  })

  it('replaces a stored key that is not 128-bit hex', () => {
    const storage = new MemoryStorage()
    storage.setItem('cortexmd-link:a', JSON.stringify({ authorKey: 'short' }))
    expect(new LinkIdentity('a', storage).authorKey()).toMatch(/^[0-9a-f]{32}$/)
  })

  it('works for the visit when storage refuses writes', () => {
    const storage = {
      getItem: () => null,
      setItem: () => {
        throw new Error('QuotaExceededError')
      },
    }
    const identity = new LinkIdentity('a', storage)
    identity.rememberName('Bob')
    expect(identity.displayName).toBe('Bob')
    expect(identity.authorKey()).toBe(identity.authorKey())
  })

  it('reads unreadable storage as empty', () => {
    const storage = new MemoryStorage()
    storage.setItem('cortexmd-link:a', '{not json')
    expect(new LinkIdentity('a', storage).displayName).toBeNull()
  })
})
