import { escapeTableCellPipes } from '@tiptap/extension-table'

// How Markdown table rows split into cells. Mirrors md-codec's lexer/block.rs.

const DELIMITER = /^ {0,3}(?:\| *)?:?-+:? *(?:\| *:?-+:? *)*(?:\| *)?$/

// The cells of `row`, as marked splits them, `\\|` read as a pipe.
export function tableCells(row) {
  const cells = ['']
  for (const [part] of row.matchAll(/\\[^]|[^]/g)) {
    if (part === '|') cells.push('')
    else cells[cells.length - 1] += part
  }
  if (!cells[0].trim()) cells.shift()
  if (cells.length && !cells.at(-1).trim()) cells.pop()
  return cells.map((cell) => cell.trim().replaceAll('\\|', '|'))
}

// How many columns a table's delimiter row has, or null for any other line.
export const tableColumns = (line) =>
  /[|:]/.test(line) && DELIMITER.test(line) ? line.match(/-+/g).length : null

// Whether `header` over `delimiter` starts a table, which takes as many cells in both.
export function opensTable(header, delimiter) {
  const columns = tableColumns(delimiter)
  if (columns === null || !header.trim()) return false
  return [header, escapeTableCellPipes(header)].some((row) => tableCells(row).length === columns)
}

// First line of `src` after its first, in the same run of text, over a delimiter row of
// another width, or -1. marked ends the text there as for a table; a cut lets it go on.
export function unevenTableStart(src) {
  let start = 0
  while (start < src.length) {
    const end = src.indexOf('\n', start)
    if (end < 0) return -1
    const line = src.slice(start, end)
    if (start > 0) {
      if (!line.trim()) return -1
      const nextEnd = src.indexOf('\n', end + 1)
      const next = src.slice(end + 1, nextEnd < 0 ? undefined : nextEnd)
      if (tableColumns(next) !== null && !opensTable(line, next)) return start
    }
    start = end + 1
  }
  return -1
}

// Past this many empty cells to fill up short rows, a table is kept as its source.
const MAX_FILLER_CELLS = 100_000

// `raw` as a code block, which keeps as written what is too much to show.
export const sourceToken = (raw) => ({
  type: 'code',
  raw,
  source: true,
  codeBlockStyle: 'indented',
  text: raw.trimEnd(),
})

// marked's table tokenizer `upstream`, except that body cells past the header's, which GFM
// drops, get columns of their own.
export const tableTokenizer = (upstream) =>
  function (src) {
    // First, as the rule reads every row.
    const [header, delimiter = ''] = src.split('\n', 2)
    if (!opensTable(header, delimiter)) return undefined
    const table = upstream.call(this, src)
    if (!table) return table
    const rows = table.raw
      .split('\n')
      .slice(2, 2 + table.rows.length)
      .map(tableCells)
    const columns = rows.reduce(
      (most, cells) => Math.max(most, cells.findLastIndex((cell) => cell) + 1),
      table.header.length,
    )
    const { length } = table.header
    const written = rows.reduce((total, cells) => total + cells.length, 0)
    if (columns * rows.length - written > MAX_FILLER_CELLS) return sourceToken(table.raw)
    if (columns === length) return table
    const widened = (cells, texts, header) => [
      ...cells,
      ...Array.from({ length: columns - length }, (_, index) => {
        const text = texts[length + index] ?? ''
        return { text, tokens: this.lexer.inline(text), header, align: null }
      }),
    ]
    return {
      ...table,
      align: [...table.align, ...Array(columns - length).fill(null)],
      header: widened(table.header, [], true),
      rows: table.rows.map((cells, index) => widened(cells, rows[index], false)),
    }
  }
