import { useCallback } from 'react'
import { loadFolds, saveFolds } from './folds.js'
import {
  keyedAfterMoves,
  keyedListed,
  keyedWithout,
  pathsAfterMoves,
  pathsListed,
  pathsWithout,
} from './pageMoves.js'
import { loadPins, savePins } from './pins.js'
import { loadRecents, saveRecents } from './recents.js'
import { loadViews, saveViews } from './pageViews.js'
import { usePageFonts } from './usePageFonts.js'
import { useVaultState } from '../vault/useVaultState.js'

const NO_PATHS = []
const NO_FOLDS = {}
const NO_VIEWS = {}

// The per-page device state of the vault at `root`: pins, recents, fonts (usePageFonts),
// folds and views (Table or Kanban), each kept as it changes. They follow their pages
// together:
// - `afterMoves(moves)`: to where `[{ from, to }]` took them;
// - `forget(page)`: without `page` and its sub-pages, gone to the Bin;
// - `keepListed(paths)`: only the listed `paths` (a Set), as another app deleted or moved
//   the rest.
export function usePageStores(root) {
  const [pins, setPins] = useVaultState(root, loadPins, savePins, NO_PATHS)
  const [recents, setRecents] = useVaultState(root, loadRecents, saveRecents, NO_PATHS)
  const [folds, setFolds] = useVaultState(root, loadFolds, saveFolds, NO_FOLDS)
  const [views, setViews] = useVaultState(root, loadViews, saveViews, NO_VIEWS)
  const fonts = usePageFonts(root)
  const { afterMoves: fontsAfterMoves, forget: forgetFonts, keepOnly: keepFontsOf } = fonts

  const afterMoves = useCallback(
    (moves) => {
      setPins((current) => pathsAfterMoves(current, moves))
      setRecents((current) => pathsAfterMoves(current, moves))
      setFolds((current) => keyedAfterMoves(current, moves))
      setViews((current) => keyedAfterMoves(current, moves))
      fontsAfterMoves(moves)
    },
    [setPins, setRecents, setFolds, setViews, fontsAfterMoves],
  )
  const forget = useCallback(
    (page) => {
      setPins((current) => pathsWithout(current, page))
      setRecents((current) => pathsWithout(current, page))
      setFolds((current) => keyedWithout(current, page))
      setViews((current) => keyedWithout(current, page))
      forgetFonts(page)
    },
    [setPins, setRecents, setFolds, setViews, forgetFonts],
  )
  const keepListed = useCallback(
    (paths) => {
      setPins((current) => pathsListed(current, paths))
      setRecents((current) => pathsListed(current, paths))
      setFolds((current) => keyedListed(current, paths))
      setViews((current) => keyedListed(current, paths))
      keepFontsOf(paths)
    },
    [setPins, setRecents, setFolds, setViews, keepFontsOf],
  )

  return {
    pins,
    setPins,
    recents,
    setRecents,
    folds,
    setFolds,
    views,
    setViews,
    fonts,
    afterMoves,
    forget,
    keepListed,
  }
}
