import { useEffect, useState } from 'react'

// A passage selected in the page's text, to start a comment thread on (docs/06 §10,
// Comments): `{ text, rect }`, `text` null when it spans lines (a thread's quote sits on one
// line, docs/01 §4); null with no selection in `root`.
export function selectedPassage(selection, root) {
  if (!selection || selection.isCollapsed || selection.rangeCount === 0 || !root) return null
  const range = selection.getRangeAt(0)
  if (!root.contains(range.commonAncestorContainer)) return null
  const raw = selection.toString()
  const text = raw.trim()
  if (!text) return null
  return { text: /[\r\n]/.test(text) ? null : text, rect: range.getBoundingClientRect() }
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
