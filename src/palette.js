import { searchDetail } from './search.js'

// What the command palette offers (docs/03 §4 item 6): notes from search, then commands.
// Commands that need features not built yet (templates, capture, Today, history, agent
// review) join this list with those features.

export const IS_APPLE =
  typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)
export const PALETTE_SHORTCUT = IS_APPLE ? '⌘K' : 'Ctrl+K'

// ⌘K on Apple platforms, Ctrl+K elsewhere, so macOS keeps Ctrl+K for its text editing.
// Non-Latin layouts fall back to the physical K key; held keys do not repeat it.
export function isPaletteShortcut(event, apple = IS_APPLE) {
  const modifier = apple
    ? Boolean(event.metaKey) && !event.ctrlKey
    : Boolean(event.ctrlKey) && !event.metaKey
  const latin = /^[a-z]$/i.test(event.key)
  const isK = latin ? event.key.toLowerCase() === 'k' : event.code === 'KeyK'
  return modifier && isK && !event.altKey && !event.shiftKey && !event.repeat
}

// Starts an untitled page at the top of the vault.
export const NEW_PAGE_COMMAND = {
  id: 'new',
  title: 'New page',
  hint: 'Start an untitled page at the top level',
  keywords: ['new', 'create', 'page', 'note'],
  action: { kind: 'create' },
}

// Opens the open note's history panel.
export const HISTORY_COMMAND = {
  id: 'history',
  title: 'Show page history',
  hint: 'Earlier versions of this page, to compare and restore',
  keywords: ['history', 'versions', 'restore', 'undo', 'revert', 'compare'],
  action: { kind: 'history' },
}

// Moves the open page, with its sub-pages, inside another page or to the top level.
export const MOVE_PAGE_COMMAND = {
  id: 'move',
  title: 'Move page to…',
  hint: 'Put this page and its sub-pages inside another page',
  keywords: ['move', 'parent', 'nest', 'reorganize', 'organise', 'organize'],
  action: { kind: 'move' },
}

// Opens another folder as the vault.
export const OPEN_VAULT_COMMAND = {
  id: 'vault',
  title: 'Open vault folder…',
  hint: 'Switch to another folder of notes',
  keywords: ['vault', 'folder', 'switch', 'open', 'workspace', 'directory'],
  action: { kind: 'vault' },
}

// Commands matching every word of `query` by title or keyword prefix.
export function filterCommands(query, commands) {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean)
  if (words.length === 0) return commands
  const terms = (command) => [...command.title.toLowerCase().split(/\s+/), ...command.keywords]
  return commands.filter((command) =>
    words.every((word) => terms(command).some((term) => term.startsWith(word))),
  )
}

// The palette's options in display order: notes first, then commands. Each option has a
// stable `id` for the listbox and an `action` the palette runs.
export function paletteOptions(noteResults, commands) {
  const notes = noteResults.map((result, index) => ({
    id: `note:${index}`,
    group: 'Notes',
    title: result.title,
    hint: searchDetail(result),
    action: { kind: 'open', path: result.path, title: result.title },
  }))
  return [...notes, ...commands.map((command) => ({ ...command, group: 'Commands' }))]
}
