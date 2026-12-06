import { TableMap, addColumn, addRow, removeColumn, removeRow } from '@tiptap/pm/tables'
import { Transform } from '@tiptap/pm/transform'

// Row and column edits behind the table controls (docs/03 §3). A `line` is
// `{ tablePos, kind: 'row' | 'column', index }`; each edit is one undo step.

// The innermost table cell around `$pos`: `{ tablePos, table, row, column }`, or null.
export function cellAround($pos) {
  for (let depth = $pos.depth; depth > 0; depth -= 1) {
    if ($pos.node(depth).type.spec.tableRole !== 'table') continue
    // The cell is the table's grandchild on the way down.
    if ($pos.depth < depth + 2) return null
    const tablePos = $pos.before(depth)
    const table = $pos.node(depth)
    const rect = TableMap.get(table).findCell($pos.before(depth + 2) - tablePos - 1)
    return { tablePos, table, row: rect.top, column: rect.left }
  }
  return null
}

// The table cell under viewport point `coords`, or null.
export function tableCellAt(view, coords) {
  const found = view.posAtCoords(coords)
  if (!found) return null
  return cellAround(view.state.doc.resolve(found.inside >= 0 ? found.inside : found.pos))
}

// The table at `tablePos` with what prosemirror-tables' edits need, from `doc`.
function tableRect(doc, tablePos) {
  const table = doc.nodeAt(tablePos)
  if (table?.type.spec.tableRole !== 'table') return null
  const map = TableMap.get(table)
  return {
    table,
    map,
    tableStart: tablePos + 1,
    left: 0,
    top: 0,
    right: map.width,
    bottom: map.height,
  }
}

export function lineCount(doc, tablePos, kind) {
  const rect = tableRect(doc, tablePos)
  if (!rect) return 0
  return kind === 'row' ? rect.map.height : rect.map.width
}

// Document positions of the cells in `line`, first to last.
function cellPositions(rect, { kind, index }) {
  const { map, tableStart } = rect
  const count = kind === 'row' ? map.width : map.height
  const positions = []
  for (let at = 0; at < count; at += 1) {
    const offset = map.map[kind === 'row' ? index * map.width + at : at * map.width + index]
    if (!positions.includes(offset)) positions.push(offset)
  }
  return positions.map((offset) => tableStart + offset)
}

// Runs one prosemirror-tables edit on the table as `tr` has it. Those edits map through
// all of a transaction's steps, so each gets a transform of its own, whose steps join `tr`.
function edit(tr, tablePos, change) {
  const rect = tableRect(tr.doc, tablePos)
  if (!rect) return false
  const own = new Transform(tr.doc)
  change(own, rect)
  own.steps.forEach((step) => tr.step(step))
  return true
}

// Keeps the shape Markdown can hold: header cells in the first row only.
// prosemirror-tables guesses new cells' types from their neighbours, which a table with
// only a header row misleads.
function keepGfmShape(tr, tablePos) {
  const table = tr.doc.nodeAt(tablePos)
  if (table?.type.spec.tableRole !== 'table') return
  const { tableHeader, tableCell } = tr.doc.type.schema.nodes
  let pos = tablePos + 1
  table.forEach((row, _offset, rowIndex) => {
    let cellPos = pos + 1
    row.forEach((cell) => {
      const type = rowIndex === 0 ? tableHeader : tableCell
      if (cell.type !== type) tr.setNodeMarkup(cellPos, type, cell.attrs)
      cellPos += cell.nodeSize
    })
    pos += row.nodeSize
  })
}

function run(editor, tablePos, change) {
  const { tr } = editor.state
  const result = change(tr)
  if (result === false) return false
  keepGfmShape(tr, tablePos)
  editor.view.dispatch(tr.scrollIntoView())
  return result ?? true
}

// Inserts an empty row or column at `index` (0 for the start, the count for the end).
export function insertLine(editor, { tablePos, kind }, index) {
  return run(editor, tablePos, (tr) =>
    edit(tr, tablePos, (own, rect) =>
      kind === 'row' ? addRow(own, rect, index) : addColumn(own, rect, index),
    ),
  )
}

// Adds `count` empty rows or columns at the end.
export function appendLines(editor, { tablePos, kind }, count) {
  return run(editor, tablePos, (tr) => {
    for (let added = 0; added < count; added += 1) {
      const fits = edit(tr, tablePos, (own, rect) =>
        kind === 'row' ? addRow(own, rect, rect.map.height) : addColumn(own, rect, rect.map.width),
      )
      if (!fits) return false
    }
  })
}

// Whether every cell in `line` holds only an empty paragraph (an image is content too).
export function isLineEmpty(doc, line) {
  const rect = tableRect(doc, line.tablePos)
  if (!rect) return false
  return cellPositions(rect, line).every((pos) => {
    const cell = doc.nodeAt(pos)
    return cell.childCount === 1 && cell.firstChild.content.size === 0
  })
}

// Removes up to `count` empty rows or columns from the end, stopping at one with
// content and always keeping the header row and one more line. Returns how many went.
export function removeEmptyEnd(editor, { tablePos, kind }, count) {
  return (
    run(editor, tablePos, (tr) => {
      let removed = 0
      while (removed < count) {
        const rect = tableRect(tr.doc, tablePos)
        const total = kind === 'row' ? rect.map.height : rect.map.width
        const index = total - 1
        if (total <= (kind === 'row' ? 2 : 1)) break
        if (!isLineEmpty(tr.doc, { tablePos, kind, index })) break
        edit(tr, tablePos, (own, current) =>
          kind === 'row' ? removeRow(own, current, index) : removeColumn(own, current, index),
        )
        removed += 1
      }
      return removed || false
    }) || 0
  )
}

// Deletes `line`; the header row and a table's last row or column stay.
export function deleteLine(editor, line) {
  if (!canDeleteLine(editor.state.doc, line)) return false
  return run(editor, line.tablePos, (tr) =>
    edit(tr, line.tablePos, (own, rect) =>
      line.kind === 'row' ? removeRow(own, rect, line.index) : removeColumn(own, rect, line.index),
    ),
  )
}

export function canDeleteLine(doc, { tablePos, kind, index }) {
  const total = lineCount(doc, tablePos, kind)
  if (kind === 'row') return index > 0 && total > 2
  return total > 1
}

// Empties every cell in `line`, keeping the cells.
export function clearLine(editor, line) {
  return run(editor, line.tablePos, (tr) => {
    const rect = tableRect(tr.doc, line.tablePos)
    if (!rect) return false
    // From the last, so earlier positions stay valid.
    for (const pos of cellPositions(rect, line).reverse()) {
      const cell = tr.doc.nodeAt(pos)
      const empty = cell.type.contentMatch.defaultType.create()
      tr.replaceWith(pos + 1, pos + cell.nodeSize - 1, empty)
    }
  })
}

// Copies `line` right after itself (below a row, right of a column). A copied header
// row becomes a body row.
export function duplicateLine(editor, line) {
  return run(editor, line.tablePos, (tr) => {
    const rect = tableRect(tr.doc, line.tablePos)
    if (!rect) return false
    if (line.kind === 'row') {
      let pos = rect.tableStart
      for (let index = 0; index <= line.index; index += 1) pos += rect.table.child(index).nodeSize
      tr.insert(pos, rect.table.child(line.index))
      return
    }
    for (const pos of cellPositions(rect, line).reverse()) {
      const cell = tr.doc.nodeAt(pos)
      tr.insert(pos + cell.nodeSize, cell.type.create(cell.attrs, cell.content))
    }
  })
}
