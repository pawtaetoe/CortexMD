// Transaction meta marking a document replaced this way.
export const REPLACED_DOCUMENT = 'replacedDocument'

// Shows `content` (editor JSON) in place of the document by replacing only the span that
// differs, so the cursor and the user's undo steps map across it. The change itself stays
// out of undo: it is not the user's, so Undo steps back through their own edits.
export function replaceDocument(editor, content) {
  const { doc, tr } = editor.state
  const next = editor.schema.nodeFromJSON(content)
  const start = doc.content.findDiffStart(next.content)
  if (start === null) return
  let { a: end, b: nextEnd } = doc.content.findDiffEnd(next.content)
  // Repeated text can make the two ends cross the start; push both past it.
  const overlap = start - Math.min(end, nextEnd)
  if (overlap > 0) {
    end += overlap
    nextEnd += overlap
  }
  tr.replace(start, end, next.slice(start, nextEnd))
  editor.view.dispatch(markReplaced(tr))
}

// Marks `tr` as a change that is not the user's: no undo step, no `update` event.
export function markReplaced(tr) {
  tr.setMeta('addToHistory', false)
  tr.setMeta('preventUpdate', true)
  return tr.setMeta(REPLACED_DOCUMENT, true)
}
