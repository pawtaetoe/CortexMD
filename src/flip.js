// FLIP motion (docs/03 §4, Look & Motion): an element that moved slides from where it was
// to where it is, by transform only, and a new one fades in; with reduced motion only what
// the user moved or added fades in.

const SLIDE_MS = 180
const FADE_MS = 120
// More moved or added in sight at once, as in a big batch, and they simply jump.
export const MAX_MOVED = 50

// Each element's running animation, cancelled by a newer move.
const running = new WeakMap()

// Where each shown element of `elements` (a Map, key to element) sits within `origin`'s
// content, as a Map of key to `{ x, y, height }`; mid-slide, where it shows. Hidden
// elements (no box, as in a folded section) are left out.
export function measure(elements, origin) {
  const { left, top } = origin.getBoundingClientRect()
  const base = { x: left - origin.scrollLeft, y: top - origin.scrollTop }
  const at = new Map()
  for (const [key, element] of elements) {
    if (!element.getClientRects().length) continue
    const rect = element.getBoundingClientRect()
    at.set(key, { x: rect.left - base.x, y: rect.top - base.y, height: rect.height })
  }
  return at
}

const animates = ([, element]) => typeof element.animate === 'function'

const fade = (element) =>
  element.animate([{ opacity: 0 }, { opacity: 1 }], { duration: FADE_MS, easing: 'ease-out' })

// Slides each element of `elements` whose key moved since `before` (from `measure`) from
// there to its place now, if it shows in `origin` before or after, and fades in each of
// `added` (a Map, key to element) that shows. Call once the change is on the page. With
// reduced motion only keys in `moved` (what the user moved) and `added` fade in.
export function play(before, elements, origin, moved, added = new Map()) {
  const kept = [...elements].filter((entry) => before.has(entry[0]) && animates(entry))
  const fresh = [...added].filter(animates)
  if (!kept.length && !fresh.length) return
  // Back at rest first, so their places now are measured, not a transform.
  for (const [, element] of [...kept, ...fresh]) running.get(element)?.cancel()
  const after = measure(new Map(kept), origin)
  const top = origin.scrollTop
  const bottom = top + origin.clientHeight
  const seen = ({ y, height }) => y < bottom && y + height > top
  const shifts = kept
    .filter(([key]) => after.has(key))
    .map(([key, element]) => ({ key, element, from: before.get(key), to: after.get(key) }))
    .filter(({ from, to }) => Math.abs(from.x - to.x) >= 1 || Math.abs(from.y - to.y) >= 1)
    .filter(({ from, to }) => seen(from) || seen(to))
  const appeared = [...measure(new Map(fresh), origin)]
    .filter(([, at]) => seen(at))
    .map(([key]) => added.get(key))
  if (shifts.length + appeared.length > MAX_MOVED) return
  const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches
  for (const element of appeared) running.set(element, fade(element))
  for (const { key, element, from, to } of shifts) {
    if (reduced && !moved.has(key)) continue
    const animation = reduced
      ? fade(element)
      : element.animate(
          [
            { transform: `translate(${from.x - to.x}px, ${from.y - to.y}px)` },
            { transform: 'none' },
          ],
          { duration: SLIDE_MS, easing: 'ease-out' },
        )
    running.set(element, animation)
  }
}

// Fades in each of `elements`, as rows new to a list, reduced motion or not; more than
// MAX_MOVED at once, as in a big batch, simply appear.
export function fadeIn(elements) {
  if (elements.length > MAX_MOVED) return
  for (const element of elements) {
    if (typeof element.animate !== 'function') continue
    running.get(element)?.cancel()
    running.set(element, fade(element))
  }
}
