import { TextSelection } from '@tiptap/pm/state'

// A primary-button press below the editor puts the caret in an empty paragraph at the end
// of the note, at its top level, never in a toggle, callout, list or table; one is added
// when the last block is not one. A folded last section unfolds, as in Markdown the new
// line is part of it; kept folded, the line would hide when the note reopens. Returns
// whether it handled the press.
export function clickBelow(view, event) {
  if (event.button !== 0 || !view.editable) return false
  if (event.clientY <= view.dom.getBoundingClientRect().bottom) return false
  event.preventDefault()
  const { doc, schema, tr } = view.state
  const last = doc.lastChild
  const empty = last?.type === schema.nodes.paragraph && last.content.size === 0
  if (!empty) tr.insert(doc.content.size, schema.nodes.paragraph.create())
  tr.setSelection(TextSelection.create(tr.doc, tr.doc.content.size - 1))
  view.dispatch(tr.scrollIntoView())
  view.focus()
  return true
}
