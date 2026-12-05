import { describe, expect, it } from 'vitest'
import {
  HISTORY_COMMAND,
  NEW_PAGE_COMMAND,
  filterCommands,
  isPaletteShortcut,
  paletteOptions,
} from '../palette.js'

const commands = [HISTORY_COMMAND, NEW_PAGE_COMMAND]
const titles = (items) => items.map((item) => item.title)

describe('isPaletteShortcut', () => {
  const key = (init) => ({ key: 'k', code: 'KeyK', ...init })

  it('is ⌘K on Apple platforms, leaving Ctrl+K to macOS text editing', () => {
    expect(isPaletteShortcut(key({ metaKey: true }), true)).toBe(true)
    expect(isPaletteShortcut(key({ ctrlKey: true }), true)).toBe(false)
  })

  it('is Ctrl+K elsewhere', () => {
    expect(isPaletteShortcut(key({ ctrlKey: true }), false)).toBe(true)
    expect(isPaletteShortcut(key({ key: 'K', ctrlKey: true }), false)).toBe(true)
    expect(isPaletteShortcut(key({ metaKey: true }), false)).toBe(false)
  })

  it('uses the physical K key on non-Latin layouts only', () => {
    expect(isPaletteShortcut(key({ key: 'л', ctrlKey: true }), false)).toBe(true)
    // Dvorak: the key labelled K is not at the KeyK position.
    expect(isPaletteShortcut(key({ key: 't', ctrlKey: true }), false)).toBe(false)
  })

  it('ignores key repeat and extra modifiers', () => {
    expect(isPaletteShortcut(key({ ctrlKey: true, repeat: true }), false)).toBe(false)
    expect(isPaletteShortcut(key({ ctrlKey: true, shiftKey: true }), false)).toBe(false)
    expect(isPaletteShortcut(key({ ctrlKey: true, altKey: true }), false)).toBe(false)
  })
})

describe('NEW_PAGE_COMMAND', () => {
  it('creates a page with no type or folder', () => {
    expect(NEW_PAGE_COMMAND.action).toEqual({ kind: 'create' })
  })
})

describe('filterCommands', () => {
  it('keeps every command for an empty query', () => {
    expect(filterCommands('  ', commands)).toEqual(commands)
  })

  it('needs every word to prefix-match a title word or keyword', () => {
    expect(titles(filterCommands('new pa', commands))).toEqual(['New page'])
    expect(titles(filterCommands('CREATE note', commands))).toEqual(['New page'])
    expect(titles(filterCommands('page', commands))).toHaveLength(2)
    expect(filterCommands('delete', commands)).toEqual([])
  })
})

describe('paletteOptions', () => {
  it('lists notes first, then commands, with unique ids', () => {
    const results = [
      { path: 'projects/a.md', title: 'A', snippet: 'alpha' },
      { path: 'projects/a.md', title: 'A', snippet: 'deck', attachment: 'Deck.pdf' },
    ]
    const options = paletteOptions(results, commands)
    expect(options.map((option) => option.group)).toEqual([
      'Notes',
      'Notes',
      'Commands',
      'Commands',
    ])
    expect(new Set(options.map((option) => option.id)).size).toBe(options.length)
    expect(options[1].hint).toBe('In Deck.pdf: deck')
    expect(options[0].action).toEqual({ kind: 'open', path: 'projects/a.md', title: 'A' })
  })
})
