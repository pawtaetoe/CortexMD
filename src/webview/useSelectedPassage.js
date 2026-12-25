import { useEffect, useState } from 'react'

// The server refuses a new thread's passage longer than this, in characters (code points).
const MAX_ANCHOR_CHARS = 5000
// A page link, picture or other thing with no text of its own, as vault-core's codec counts it
// (`Document::selectable_text` in crates/md-codec/src/model.rs): change both together.
const NOT_TEXT = '\uFFFC'

const textIn = (doc, from, to) => doc.textBetween(from, to, '\n', NOT_TEXT)

// A passage selected in the page's text, to start a comment thread on (docs/06 §10,
// Comments): `{ text, from, to, rect, problem }`, `from` and `to` its place in the document;
// null with no selection in the page.
// - `text` is null when the passage can't be commented on, and `problem` then says why.
// - A thread's quote sits on one line (docs/01 §4), within the server's length cap.
export function selectedPassage(selection, view) {
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null
  const range = selection.getRangeAt(0)
  if (!view.dom.contains(range.commonAncestorContainer)) return null
  const shown = selection.toString().trim()
  if (!shown) return null
  const rect = range.getBoundingClientRect()
  const refused = (problem) => ({ text: null, rect, problem })
  const { doc } = view.state
  let from = view.posAtDOM(range.startContainer, range.startOffset, -1)
  let to = view.posAtDOM(range.endContainer, range.endOffset, 1)
  const text = textIn(doc, from, to).trim()
  if (/[\r\n]/.test(shown) || text.includes('\n')) {
    return refused('Select text within one paragraph to comment.')
  }
  if ([...text].length > MAX_ANCHOR_CHARS) {
    return refused(`Select at most ${MAX_ANCHOR_CHARS.toLocaleString('en')} characters to comment.`)
  }
  if (!text || text.includes(NOT_TEXT) || holdsCode(doc, from, to)) {
    return refused('Select words outside page links, code and pictures to comment.')
  }
  while (textIn(doc, from + 1, to).trim() === text) from += 1
  while (textIn(doc, from, to - 1).trim() === text) to -= 1
  return { text, from, to, rect, problem: null }
}

function holdsCode(doc, from, to) {
  let found = false
  doc.nodesBetween(from, to, (node) => {
    found ||= node.isInline
      ? node.marks.some((mark) => mark.type.spec.code)
      : Boolean(node.type.spec.code)
  })
  return found
}

// Which of the places the page shows `text` at is the one from `from` to `to`: `{ nth, of }`,
// `nth` from 0. One that no longer holds `text` is none of them, which the server refuses.
export function placeOf(doc, { from, to }, text) {
  if (textIn(doc, from, Math.max(from, to)) !== text) return { nth: 0, of: 0 }
  const page = textIn(doc, 0, doc.content.size)
  const chosen = textIn(doc, 0, from).length
  let [nth, of] = [0, 0]
  for (let at = page.indexOf(text); at >= 0; at = page.indexOf(text, at + 1)) {
    if (at < chosen) nth += 1
    of += 1
  }
  return { nth, of }
}

// The passage selected in the editor's page now, following the selection while `enabled`.
export function useSelectedPassage(editor, enabled) {
  const [passage, setPassage] = useState(null)
  useEffect(() => {
    if (!enabled || !editor) return undefined
    const follow = () => setPassage(selectedPassage(document.getSelection(), editor.view))
    document.addEventListener('selectionchange', follow)
    return () => {
      document.removeEventListener('selectionchange', follow)
      setPassage(null)
    }
  }, [editor, enabled])
  return passage
}
