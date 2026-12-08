import { flushSync } from 'react-dom'

// WebKitGTK (Linux) supports the API but redraws the captured views on every frame, so its
// transitions stutter; there the plain `view-enter` animation runs instead.
const isWebKitGtk = () =>
  /Linux.*AppleWebKit.*Safari\//.test(navigator.userAgent) && !/Chrome\//.test(navigator.userAgent)

// Whether the user asked for less motion.
export const reducesMotion = () =>
  Boolean(globalThis.matchMedia?.('(prefers-reduced-motion: reduce)').matches)

// Shows a view change with motion (docs/03 §4, Look & Motion): the old view crossfades into
// the new one with a slight slide, and `from`, the element that was clicked, if any, morphs
// into the opened note's title (`.note-title`). `update` changes React state.
// Without the View Transitions API, or on WebKitGTK, it simply runs `update`; the new view's
// `view-enter` animation is the fallback. Reduced motion keeps the crossfade and skips the morph.
export function showView(update, from = null) {
  if (typeof document.startViewTransition !== 'function' || isWebKitGtk()) {
    update()
    return
  }
  const root = document.documentElement
  const morph = from !== null && !reducesMotion()
  // Only the old view's source and the new view's title carry the shared name, never both.
  if (morph) from.setAttribute('data-morph-from', '')
  root.classList.add('view-transition')
  const transition = document.startViewTransition(() => {
    flushSync(update)
    from?.removeAttribute('data-morph-from')
    if (morph) root.classList.add('morph-to-title')
  })
  transition.finished.finally(() => root.classList.remove('view-transition', 'morph-to-title'))
}

// The sidebar row or search result for `path`, which morphs into the note it opens.
export function noteSource(path) {
  return document.querySelector(`[data-note-link="${CSS.escape(path)}"]`)
}
