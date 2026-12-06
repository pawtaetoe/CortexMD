import { useCallback, useEffect, useState } from 'react'
import {
  choosePageFont,
  fontFor,
  loadFontDefaults,
  loadPageFonts,
  pageFontsAfterMoves,
  pageFontsListed,
  pageFontsWithout,
  saveFontDefaults,
  savePageFonts,
} from './noteFont.js'

// The notes' fonts for the vault at `root` (noteFont.js), kept as they change.
export function usePageFonts(root) {
  const [defaults, setDefaults] = useState(loadFontDefaults)
  const [pages, setPages] = useState(() => (root ? loadPageFonts(root) : {}))
  // Another vault has its own per-page choices.
  const [pagesFor, setPagesFor] = useState(root)
  if (root !== pagesFor) {
    setPagesFor(root)
    setPages(root ? loadPageFonts(root) : {})
  }
  useEffect(() => {
    if (root) savePageFonts(root, pages)
  }, [root, pages])

  const chooseDefault = useCallback((kind, id) => {
    setDefaults((current) => {
      const next = { ...current, [kind]: id }
      saveFontDefaults(next)
      return next
    })
  }, [])

  return {
    defaults,
    chooseDefault,
    fontOf: useCallback((path) => fontFor(pages, path, defaults), [pages, defaults]),
    choose: useCallback(
      (path, kind, id) => setPages((current) => choosePageFont(current, path, kind, id, defaults)),
      [defaults],
    ),
    afterMoves: useCallback(
      (moves) => setPages((current) => pageFontsAfterMoves(current, moves)),
      [],
    ),
    forget: useCallback((page) => setPages((current) => pageFontsWithout(current, page)), []),
    keepOnly: useCallback((paths) => setPages((current) => pageFontsListed(current, paths)), []),
  }
}
