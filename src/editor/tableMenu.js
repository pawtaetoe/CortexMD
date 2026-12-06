import {
  canDeleteLine,
  cellAround,
  clearLine,
  deleteLine,
  duplicateLine,
  insertLine,
} from './tableCommands.js'

// The menu items for a table row or column (docs/03 §3), shared by its grip and the
// block menu. Ids are `<kind>:<action>`; what can't apply is disabled.
export function lineItems(doc, line) {
  const row = line.kind === 'row'
  const id = (action) => `${line.kind}:${action}`
  return [
    // Above the header row would make a second header, which Markdown can't hold.
    {
      id: id('before'),
      label: row ? 'Insert row above' : 'Insert column left',
      disabled: row && line.index === 0,
    },
    { id: id('after'), label: row ? 'Insert row below' : 'Insert column right' },
    { id: id('duplicate'), label: row ? 'Duplicate row' : 'Duplicate column' },
    { id: id('clear'), label: 'Clear contents' },
    {
      id: id('delete'),
      label: row ? 'Delete row' : 'Delete column',
      disabled: !canDeleteLine(doc, line),
    },
  ]
}

// Runs item `id` from `lineItems` on the row or column `lines[kind]`. False if the id is
// not one of them.
export function runLineItem(editor, lines, id) {
  const [kind, action] = id.split(':')
  const line = lines[kind]
  const actions = {
    before: () => insertLine(editor, line, line.index),
    after: () => insertLine(editor, line, line.index + 1),
    duplicate: () => duplicateLine(editor, line),
    clear: () => clearLine(editor, line),
    delete: () => deleteLine(editor, line),
  }
  if (!line || !actions[action]) return false
  // The note changed meanwhile, so the table is no longer where it was.
  if (editor.state.doc.nodeAt(line.tablePos)?.type.spec.tableRole !== 'table') return true
  actions[action]()
  return true
}

// The row and column of `cell` (from `cellAround`), as `runLineItem` takes them.
export function cellLines({ tablePos, row, column }) {
  return {
    row: { tablePos, kind: 'row', index: row },
    column: { tablePos, kind: 'column', index: column },
  }
}

// The caret's row and column, or null outside a table.
export function caretLines(state) {
  const cell = cellAround(state.selection.$from)
  return cell && cellLines(cell)
}
