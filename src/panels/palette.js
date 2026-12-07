import { ancestorPages } from '../pages/noteTree.js'
import { isModShortcut } from '../ui/keys.js'
import { SIDE_LABELS, plainPath, sideOf } from '../vault/sides.js'
import { searchDetail } from './search.js'

// What the command palette offers (docs/03 §4 item 6): recent pages on an empty query,
// notes from search, then commands.

export const IS_APPLE =
  typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)
export const PALETTE_SHORTCUT = IS_APPLE ? '⌘K' : 'Ctrl+K'

// ⌘K on Apple platforms, Ctrl+K elsewhere, so macOS keeps Ctrl+K for its text editing.
export function isPaletteShortcut(event, apple = IS_APPLE) {
  return isModShortcut(event, 'k', { apple })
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

// Request agent review, in each mode: sets the open page's `review_mode` and copies a
// prompt for the user's agent (docs/03 §4 item 1).
export const REVIEW_COMMANDS = [
  {
    id: 'review-comments',
    title: 'Request agent review: comments only',
    hint: 'Copy a prompt asking your agent to comment on this page',
    keywords: ['review', 'agent', 'comment', 'feedback', 'ai'],
    action: { kind: 'review', mode: 'comment_only' },
  },
  {
    id: 'review-suggest',
    title: 'Request agent review: comments and changes',
    hint: 'Copy a prompt asking your agent to comment and propose changes',
    keywords: ['review', 'agent', 'suggest', 'changes', 'edit', 'feedback', 'ai'],
    action: { kind: 'review', mode: 'suggest' },
  },
]

// Opens another folder as the vault.
export const OPEN_VAULT_COMMAND = {
  id: 'vault',
  title: 'Open vault folder…',
  hint: 'Switch to another folder of notes',
  keywords: ['vault', 'folder', 'switch', 'open', 'workspace', 'directory'],
  action: { kind: 'vault' },
}

// Imports a Notion export zip under a new import page (docs/03 §6); desktop only.
export const NOTION_IMPORT_COMMAND = {
  id: 'notion',
  title: 'Import from Notion…',
  hint: 'Bring in pages from a Notion Markdown & CSV export',
  keywords: ['import', 'notion', 'export', 'zip', 'migrate', 'bring'],
  action: { kind: 'notion' },
}

// Opens today's inbox page, made from templates/daily.md when there is one (docs/03 §4 item 7).
export const TODAY_COMMAND = {
  id: 'today',
  title: 'Open Today',
  hint: 'Today’s inbox page, where captures go',
  keywords: ['today', 'daily', 'journal', 'inbox', 'date'],
  action: { kind: 'today' },
}

// Shows the mirrored GitHub issues (docs/04 §3).
export const ISSUES_COMMAND = {
  id: 'issues',
  title: 'Show GitHub issues',
  hint: 'Issues from the repositories brought in, as a list or board',
  keywords: ['issues', 'github', 'board', 'tasks', 'tickets', 'work'],
  action: { kind: 'issues' },
}

// Opens Repository admin (docs/04 §5); offered only while an admin token is set.
export const ADMIN_COMMAND = {
  id: 'admin',
  title: 'Manage GitHub repository',
  hint: 'Settings, people, secrets and automation of a repository',
  keywords: ['manage', 'github', 'repository', 'repo', 'admin', 'secrets', 'collaborators'],
  action: { kind: 'admin' },
}

const VIEW_HINTS = {
  table: 'Show the pages inside this one as a table',
  kanban: 'Show the pages inside this one as a board by status',
  document: 'Show this page as a document again',
}

// Steps the open page through Document, Table and Kanban; `next` is the view it goes to.
export function viewCommand(next) {
  return {
    id: 'view',
    title: 'Toggle Table/Kanban',
    hint: VIEW_HINTS[next],
    keywords: ['table', 'kanban', 'board', 'view', 'document', 'database', 'toggle'],
    action: { kind: 'view', view: next },
  }
}

// Whether `path` is a template: under the root `templates/` folder, in any case (docs/01 §1).
export function isTemplate(path) {
  return plainPath(path).toLowerCase().startsWith('templates/')
}

// "New from template" for each template (`{ path, title }`), by title; `labelSides` names
// the side each is on.
export function templateCommands(templates, labelSides = false) {
  return [...templates]
    .sort((a, b) => a.title.localeCompare(b.title))
    .map((template) => ({
      id: `template:${encodeURIComponent(template.path)}`,
      title: `New from template: ${template.title}`,
      hint: labelSides
        ? `A new page from this ${SIDE_LABELS[sideOf(template.path)]} template`
        : 'A new page from this template, its placeholders filled',
      keywords: ['new', 'template', 'create', 'page'],
      action: { kind: 'template', path: template.path, title: template.title },
    }))
}

// The commands to offer: History, Move and review only with a page open, nothing that
// changes a read-only vault or needs its history, and no folder to open or Notion import on a
// phone, whose vault is the app's own (`mobile`).
// - `nextView`: the view Toggle Table/Kanban goes to, given only for a page with sub-pages.
// - `templates`: template commands, from `templateCommands`.
// - `admin`: an admin token is set, so repositories can be managed.
export function paletteCommands({
  noteIsOpen,
  readOnly,
  mobile = false,
  nextView = null,
  templates = [],
  admin = false,
}) {
  const openVault = mobile ? [] : [OPEN_VAULT_COMMAND]
  const notionImport = mobile ? [] : [NOTION_IMPORT_COMMAND]
  const toggleView = nextView ? [viewCommand(nextView)] : []
  const manage = admin ? [ADMIN_COMMAND] : []
  if (readOnly) return [...toggleView, ISSUES_COMMAND, ...manage, ...openVault]
  return [
    ...(noteIsOpen ? [HISTORY_COMMAND, MOVE_PAGE_COMMAND, ...REVIEW_COMMANDS] : []),
    ...toggleView,
    NEW_PAGE_COMMAND,
    TODAY_COMMAND,
    ISSUES_COMMAND,
    ...manage,
    ...templates,
    ...notionImport,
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
