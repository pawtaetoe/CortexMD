import { ancestorPages } from '../pages/noteTree.js'
import { SIDE_LABELS, sideOf } from '../vault/sides.js'
import { searchDetail } from './search.js'

// What the command palette offers (docs/03 §4 item 6): recent pages on an empty query,
// notes from search, then commands.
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

// The commands to offer: History and Move only with a page open, nothing that changes a
// read-only vault or needs its history, and no folder to open on a phone, whose vault is
// the app's own (`mobile`).
export function paletteCommands({ noteIsOpen, readOnly, mobile = false }) {
  const openVault = mobile ? [] : [OPEN_VAULT_COMMAND]
  if (readOnly) return openVault
  return [
    ...(noteIsOpen ? [HISTORY_COMMAND, MOVE_PAGE_COMMAND] : []),
    NEW_PAGE_COMMAND,
    ...openVault,
  ]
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

// The titles of the pages holding `path`, as "Projects / CortexMD"; '' at the top level.
function parentPath(path, titles) {
  return ancestorPages(path, titles)
    .map((page) => page.title)
    .join(' / ')
}

// The palette's options in display order: recent pages, notes from search, then commands.
// Each option has a stable `id` for the listbox and an `action` the palette runs; a page
// also has its `parent` path, so same-named pages can be told apart, and its `side`,
// Server or Local, while `labelSides` (else null).
// - `recent`: listed notes (`{ path, title }`), shown for an empty query only.
// - `titles`: every note's path to its title.
export function paletteOptions(noteResults, recent, commands, titles, labelSides = false) {
  const page = (group, id, note, hint) => ({
    id,
    group,
    title: note.title,
    side: labelSides ? SIDE_LABELS[sideOf(note.path)] : null,
    parent: parentPath(note.path, titles),
    hint,
    action: { kind: 'open', path: note.path, title: note.title },
  })
  return [
    // By path, so the highlight stays on its page as the list reloads.
    ...recent.map((note) => page('Recent', `recent:${encodeURIComponent(note.path)}`, note)),
    ...noteResults.map((result, index) =>
      page('Notes', `note:${index}`, result, searchDetail(result)),
    ),
    ...commands.map((command) => ({ ...command, group: 'Commands' })),
  ]
}
