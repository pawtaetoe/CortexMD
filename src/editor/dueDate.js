import { TextSelection } from '@tiptap/pm/state'

// Obsidian Tasks' due-date marker, which makes a to-do a dated task (docs/01 §7).
const MARK = '📅 '

// Inserts `📅 date` at the caret of a to-do's own line, spaced from the text around it, and
// selects the date to type over. False, changing nothing, anywhere else.
// - Not after a line break, as the Calendar reads only the to-do's first line.
// - Unmarked, as a date closed by `**` or `](` doesn't count.
export function insertDueDate(tr, dispatch, date) {
  const { $from, empty } = tr.selection
  const item = $from.depth > 1 ? $from.node(-1) : null
  if (!empty || item?.type.name !== 'taskItem' || $from.index(-1) !== 0) return false
  let broken = false
  $from.parent.forEach((node, offset) => {
    if (offset < $from.parentOffset && node.type.name === 'hardBreak') broken = true
  })
  if (broken) return false
  if (!dispatch) return true
  const spaced = (node, edge) => !node || (node.isText && /\s/.test(node.text.at(edge)))
  const lead = spaced($from.nodeBefore, -1) ? '' : ' '
  // A date must end the line or be followed by a space to count.
  const trail = $from.nodeAfter && !spaced($from.nodeAfter, 0) ? ' ' : ''
  tr.insert($from.pos, tr.doc.type.schema.text(`${lead}${MARK}${date}${trail}`))
  const start = $from.pos + lead.length + MARK.length
  tr.setSelection(TextSelection.create(tr.doc, start, start + date.length))
  return true
}
