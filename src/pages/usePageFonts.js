import { useCallback, useState } from 'react'
import {
  choosePageFont,
  fontFor,
  loadFontDefaults,
  loadPageFonts,
  saveFontDefaults,
  savePageFonts,
} from './noteFont.js'
import { keyedAfterMoves, keyedListed, keyedWithout } from './pageMoves.js'
import { useVaultState } from '../vault/useVaultState.js'

const NONE = {}

// The notes' fonts for the vault at `root` (noteFont.js), kept as they change.
export function usePageFonts(root) {
  const [defaults, setDefaults] = useState(loadFontDefaults)
  const [pages, setPages] = useVaultState(root, loadPageFonts, savePageFonts, NONE)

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
      [defaults, setPages],
    ),
    afterMoves: useCallback(
      (moves) => setPages((current) => keyedAfterMoves(current, moves)),
      [setPages],
    ),
    forget: useCallback((page) => setPages((current) => keyedWithout(current, page)), [setPages]),
    keepOnly: useCallback(
      (paths) => setPages((current) => keyedListed(current, paths)),
      [setPages],
    ),
  }
}
