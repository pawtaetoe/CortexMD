import { describe, expect, it } from 'vitest'
import {
  HISTORY_COMMAND,
  NEW_PAGE_COMMAND,
  filterCommands,
  isPaletteShortcut,
  isTemplate,
  paletteCommands,
  paletteOptions,
  templateCommands,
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

describe('paletteCommands', () => {
  const ids = (options) => paletteCommands(options).map((command) => command.id)

  it('offers History, Move and agent review only with a page open', () => {
    expect(ids({ noteIsOpen: true, readOnly: false })).toEqual([
      'history',
      'move',
      'review-comments',
      'review-suggest',
      'new',
      'today',
      'issues',
      'notion',
      'vault',
    ])
    expect(ids({ noteIsOpen: false, readOnly: false })).toEqual([
      'new',
      'today',
      'issues',
      'notion',
      'vault',
    ])
  })

  it('offers nothing that changes a read-only vault, but views still toggle', () => {
    const templates = templateCommands([{ path: 'templates/a.md', title: 'A' }])
    expect(ids({ noteIsOpen: true, readOnly: true, templates })).toEqual(['issues', 'vault'])
    expect(ids({ noteIsOpen: true, readOnly: true, nextView: 'table' })).toEqual([
      'view',
      'issues',
      'vault',
    ])
  })

  it('offers Manage GitHub repository only while an admin token is set, read-only too', () => {
    expect(ids({ noteIsOpen: false, readOnly: false, admin: true })).toEqual([
      'new',
      'today',
      'issues',
      'admin',
      'notion',
      'vault',
    ])
    expect(ids({ noteIsOpen: false, readOnly: true, admin: true })).toEqual([
      'issues',
      'admin',
      'vault',
    ])
    const found = filterCommands('manage repo', paletteCommands({ noteIsOpen: false, admin: true }))
    expect(titles(found)).toEqual(['Manage GitHub repository'])
    expect(found[0].action).toEqual({ kind: 'admin' })
  })

  it('offers Import from Notion on desktop only, and never for a read-only vault', () => {
    const found = filterCommands('notion', paletteCommands({ noteIsOpen: false, readOnly: false }))
    expect(titles(found)).toEqual(['Import from Notion…'])
    expect(found[0].action).toEqual({ kind: 'notion' })
    expect(ids({ noteIsOpen: false, readOnly: false, mobile: true })).toEqual([
      'new',
      'today',
      'issues',
    ])
  })

  it('toggles Table/Kanban only for a page with sub-pages, naming the next view', () => {
    const view = paletteCommands({ noteIsOpen: true, readOnly: false, nextView: 'kanban' })
    const toggle = view.find((command) => command.id === 'view')
    expect(toggle.title).toBe('Toggle Table/Kanban')
    expect(toggle.action).toEqual({ kind: 'view', view: 'kanban' })
    expect(toggle.hint).toMatch(/board by status/)
    expect(ids({ noteIsOpen: true, readOnly: false })).not.toContain('view')
  })

  it('lists a New from template command per template, by title', () => {
    const templates = templateCommands([
      { path: 'templates/weekly.md', title: 'Weekly' },
      { path: 'server:templates/daily.md', title: 'Daily' },
    ])
    const found = filterCommands(
      'new from temp',
      paletteCommands({ noteIsOpen: false, readOnly: false, mobile: true, templates }),
    )
    expect(titles(found)).toEqual(['New from template: Daily', 'New from template: Weekly'])
    expect(found[0].action).toEqual({
      kind: 'template',
      path: 'server:templates/daily.md',
      title: 'Daily',
    })
  })
})

describe('isTemplate', () => {
  it('is any note under the root templates folder, in any case, on either side', () => {
    expect(isTemplate('templates/daily.md')).toBe(true)
    expect(isTemplate('Templates/Daily.md')).toBe(true)
    expect(isTemplate('server:templates/a/b.md')).toBe(true)
    expect(isTemplate('notes/templates/daily.md')).toBe(false)
    expect(isTemplate('templates.md')).toBe(false)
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
    const options = paletteOptions(results, [], commands, new Map())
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

  it('lists recent pages first, with no hint, opening them like notes', () => {
    const recent = [{ path: 'b.md', title: 'B' }]
    const results = [{ path: 'a.md', title: 'A', snippet: 'alpha' }]
    const options = paletteOptions(results, recent, commands, new Map())
    expect(options.map((option) => option.group)).toEqual([
      'Recent',
      'Notes',
      'Commands',
      'Commands',
    ])
    expect(options[0]).toMatchObject({
      title: 'B',
      hint: undefined,
      action: { kind: 'open', path: 'b.md', title: 'B' },
    })
    expect(new Set(options.map((option) => option.id)).size).toBe(options.length)
  })

  it('gives each page its parent path, and a top-level page none', () => {
    const titles = new Map([
      ['projects.md', 'Projects'],
      ['projects/cortex.md', 'CortexMD'],
    ])
    const recent = [{ path: 'projects/cortex/plan.md', title: 'Plan' }]
    const results = [
      { path: 'plan.md', title: 'Plan', snippet: '' },
      { path: 'meetings/plan.md', title: 'Plan', snippet: '' },
    ]
    const parents = paletteOptions(results, recent, [], titles).map((option) => option.parent)
    expect(parents).toEqual(['Projects / CortexMD', '', 'meetings'])
  })
})
