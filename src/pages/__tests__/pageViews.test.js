import { describe, expect, it } from 'vitest'
import { hasSubPages, loadViews, nextView, saveViews, viewsWith } from '../pageViews.js'

function memoryStorage() {
  const items = new Map()
  return {
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => items.set(key, value),
    removeItem: (key) => items.delete(key),
  }
}

describe('page views', () => {
  it('remembers Table and Kanban per page and per vault, Document by leaving it out', () => {
    const storage = memoryStorage()
    let views = viewsWith({}, 'board.md', 'kanban')
    views = viewsWith(views, 'people.md', 'table')
    views = viewsWith(views, 'people.md', 'document')
    saveViews('/vault', views, storage)
    expect(loadViews('/vault', storage)).toEqual({ 'board.md': 'kanban' })
    expect(loadViews('/other', storage)).toEqual({})
  })

  it('drops views it doesn’t know from storage', () => {
    const storage = memoryStorage()
    saveViews('/vault', { 'a.md': 'gallery', 'b.md': 'table' }, storage)
    expect(loadViews('/vault', storage)).toEqual({ 'b.md': 'table' })
  })

  it('toggles Document, Table, Kanban and round again', () => {
    expect(nextView('document')).toBe('table')
    expect(nextView('table')).toBe('kanban')
    expect(nextView('kanban')).toBe('document')
  })

  it('offers views only to a page with pages inside it', () => {
    const titles = new Map([
      ['board.md', 'Board'],
      ['board/ship.md', 'Ship'],
      ['boardroom.md', 'Boardroom'],
      ['server:board.md', 'Board'],
    ])
    expect(hasSubPages('board.md', titles)).toBe(true)
    expect(hasSubPages('boardroom.md', titles)).toBe(false)
    expect(hasSubPages('server:board.md', titles)).toBe(false)
    expect(hasSubPages(null, titles)).toBe(false)
  })
})
