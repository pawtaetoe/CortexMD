import { TextSelection } from '@tiptap/pm/state'
import { isDay } from '../calendar/calendarDates.js'

// Obsidian Tasks' due-date marker, which makes a to-do a dated task (docs/01 §7).
const MARK = '📅 '
// A due date as the Calendar reads it: the marker, a date, then a space or the line's end.
const DATED = /📅\s*\d{4}-\d{2}-\d{2}(?=\s|$)/gu
const DATE_LENGTH = 10

// Where the last due date the Calendar reads on the caret's line, before any line break,
// is, else null. Only an unmarked real day counts, as marks write `**` or `](` around it.
function dueDateAt($from) {
  let line = ''
  const positions = []
  const marked = []
  let ended = false
  $from.parent.forEach((node, offset) => {
    if (ended || node.type.name === 'hardBreak') return void (ended = true)
    // Other inline nodes, as links, take one position and are no space.
    const text = node.isText ? node.text : '￼'
    for (let i = 0; i < text.length; i += 1) {
      positions.push($from.start() + offset + i)
      marked.push(node.marks.length > 0)
    }
    line += text
  })
  const read = ({ index, 0: match }) =>
    isDay(match.slice(-DATE_LENGTH)) && !marked.slice(index, index + match.length).some(Boolean)
  const last = [...line.matchAll(DATED)].filter(read).at(-1)
  if (!last) return null
  const from = positions[last.index + last[0].length - DATE_LENGTH]
  return { from, to: from + DATE_LENGTH }
}

// Inserts `📅 date` at the caret of a to-do's own line, spaced from the text around it, and
// selects the date to type over. False, changing nothing, anywhere else.
// - Not after a line break, as the Calendar reads only the to-do's first line.
// - Unmarked, as a date closed by `**` or `](` doesn't count.
// - A line with a due date the Calendar reads gets no second one: it's selected instead.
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
  const existing = dueDateAt($from)
  if (existing) {
    tr.setSelection(TextSelection.create(tr.doc, existing.from, existing.to))
    return true
  }
  const spaced = (node, edge) => !node || (node.isText && /\s/.test(node.text.at(edge)))
  const lead = spaced($from.nodeBefore, -1) ? '' : ' '
  // A date must end the line or be followed by a space to count.
  const trail = $from.nodeAfter && !spaced($from.nodeAfter, 0) ? ' ' : ''
  tr.insert($from.pos, tr.doc.type.schema.text(`${lead}${MARK}${date}${trail}`))
  const start = $from.pos + lead.length + MARK.length
  tr.setSelection(TextSelection.create(tr.doc, start, start + date.length))
  return true
}
