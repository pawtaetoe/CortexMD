// Space between a popover and what opened it, and kept from the window's edges.
const GAP_PX = 4
const MARGIN_PX = 8

// Puts the fixed `element` below `anchor` (viewport `{ left, top, bottom }`), or above it
// when there is no room, inside the window either way. Sets `--menu-origin` so the
// opening animation grows from the anchor.
export function placePopover(element, anchor) {
  // Layout size: an opening scale animation would make the visible box read small.
  const { offsetWidth: width, offsetHeight: height } = element
  const below = anchor.bottom + GAP_PX
  const fitsBelow = below + height <= window.innerHeight - MARGIN_PX
  const top = fitsBelow ? below : Math.max(MARGIN_PX, anchor.top - GAP_PX - height)
  const left = Math.max(MARGIN_PX, Math.min(anchor.left, window.innerWidth - width - MARGIN_PX))
  element.style.top = `${top}px`
  element.style.left = `${left}px`
  element.style.setProperty('--menu-origin', fitsBelow ? 'top left' : 'bottom left')
}
