import { useEffect, useState } from 'react'

// The server refuses a new thread's passage longer than this, in characters (code points).
const MAX_ANCHOR_CHARS = 5000

// A passage selected in the page's text, to start a comment thread on (docs/06 §10,
// Comments): `{ text, rect, problem }`; null with no selection in `root`.
// - `text` is null when the passage can't be commented on, and `problem` then says why.
// - A thread's quote sits on one line (docs/01 §4), within the server's length cap.
export function selectedPassage(selection, root) {
  if (!selection || selection.isCollapsed || selection.rangeCount === 0 || !root) return null
  const range = selection.getRangeAt(0)
  if (!root.contains(range.commonAncestorContainer)) return null
  const text = selection.toString().trim()
  if (!text) return null
  const rect = range.getBoundingClientRect()
  if (/[\r\n]/.test(text)) {
    return { text: null, rect, problem: 'Select text within one paragraph to comment.' }
  }
  if ([...text].length > MAX_ANCHOR_CHARS) {
    return {
      text: null,
      rect,
      problem: `Select at most ${MAX_ANCHOR_CHARS.toLocaleString('en')} characters to comment.`,
    }
  }
  return { text, rect, problem: null }
}

// The passage selected in `root` now, following the selection while `enabled`.
export function useSelectedPassage(root, enabled) {
  const [passage, setPassage] = useState(null)
  useEffect(() => {
    if (!enabled || !root) return undefined
    const follow = () => setPassage(selectedPassage(document.getSelection(), root))
    document.addEventListener('selectionchange', follow)
    return () => {
      document.removeEventListener('selectionchange', follow)
      setPassage(null)
    }
  }, [root, enabled])
  return passage
}
