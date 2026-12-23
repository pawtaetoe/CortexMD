import {
  Table,
  TableCell,
  TableHeader,
  TableRow,
  TableView,
  escapeTableCellPipes,
} from '@tiptap/extension-table'
import { unevenTableStart } from '../tableRows.js'

// Column widths live in a comment line just above the table, in pixels, `-` for a column
// left to share the rest: `<!-- column-widths: 160 - 240 -->` (docs/03 §3).
const WIDTHS_LINE = /^<!-- column-widths:((?: +(?:\d+|-))+) -->[ \t]*\n/

// The table `src` starts with, when it has bare pipes in code, which marked splits cells at.
// Upstream's tokenizer took one line too many when more followed the table.
function tableWithCodePipes(src, helper) {
  const text = helper.tableText(src)?.replace(/\n{2,}$/, '')
  const escaped = text?.split('\n').map(escapeTableCellPipes).join('\n')
  if (escaped === text) return undefined
  const [table] = helper.blockTokens(escaped)
  // Escaped pipes add no lines, so its rows are those of `text`.
  return table?.type === 'table' ? { ...table, raw: text } : undefined
}

// Pixel width per column from the comment's values, null where unset.
export function parseColumnWidths(values) {
  return values
    .trim()
    .split(/ +/)
    .map((value) => (value === '-' ? null : Number(value)))
}

// Widths set on the table's first row, or null when none is.
export function columnWidths(node) {
  const widths = []
  for (const cell of node.content?.[0]?.content ?? []) {
    const { colspan = 1, colwidth } = cell.attrs ?? {}
    for (let index = 0; index < colspan; index += 1) widths.push(colwidth?.[index] ?? null)
  }
  return widths.some(Boolean) ? widths : null
}

// Puts `widths` on every cell of each column (Markdown tables have no merged cells).
function withWidths(table, widths) {
  return {
    ...table,
    content: table.content.map((row) => ({
      ...row,
      content: row.content.map((cell, index) =>
        widths[index] ? { ...cell, attrs: { ...cell.attrs, colwidth: [widths[index]] } } : cell,
      ),
    })),
  }
}

// Upstream's view never drops a column width once set, so an undone resize would stay.
class ResizableTableView extends TableView {
  update(node) {
    if (!super.update(node)) return false
    const widths = columnWidths(node.toJSON()) ?? []
    Array.from(this.colgroup.children).forEach((col, index) => {
      if (!widths[index]) col.style.removeProperty('width')
    })
    return true
  }
}

// Upstream wraps tables in newlines, adding blank lines on first save.
export const CanonicalTable = Table.extend({
  addOptions() {
    return { ...this.parent(), resizable: true, cellMinWidth: 80, View: ResizableTableView }
  },

  markdownTokenizer: {
    name: 'table',
    level: 'block',
    start: (src) => {
      const comment = src.search(/^<!-- column-widths:/m)
      const table = unevenTableStart(src)
      if (comment < 0) return table
      return table < 0 ? comment : Math.min(comment, table)
    },
    tokenize(src, _tokens, helper) {
      const line = WIDTHS_LINE.exec(src)
      if (!line) return helper.attempt(() => tableWithCodePipes(src, helper))
      // Only a table right below the comment takes it; otherwise it stays text. Lexing
      // just up to the blank line keeps later tables from being lexed again and again.
      const rest = src.slice(line[0].length)
      const end = rest.indexOf('\n\n')
      const body = end < 0 ? rest : rest.slice(0, end + 1)
      const table = helper.attempt(() => {
        const [first] = helper.blockTokens(body)
        return first?.type === 'table' && rest.startsWith(first.raw) ? first : undefined
      })
      return table && { ...table, raw: line[0] + table.raw, widths: parseColumnWidths(line[1]) }
    },
  },

  parseMarkdown(token, h) {
    const table = this.parent(token, h)
    return token.widths ? withWidths(table, token.widths) : table
  },

  renderMarkdown(node, h, ctx) {
    const markdown = this.parent(node, h, ctx).replace(/^\n+|\n+$/g, '')
    const widths = columnWidths(node)
    if (!widths) return markdown
    const values = widths.map((width) => (width ? Math.round(width) : '-')).join(' ')
    return `<!-- column-widths: ${values} -->\n${markdown}`
  },
})

export { TableCell, TableHeader, TableRow }
