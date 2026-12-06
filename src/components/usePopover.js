import { useEffect, useLayoutEffect } from 'react'
import { placePopover } from './placePopover.js'

// A panel that opens from a button: placed by `anchor`, focused when it opens, and closed
// by a click elsewhere unless `holding`. Focus that falls to the page, as the control
// holding it goes or is disabled, comes back to the panel, so Esc still reaches it.
// - `panel`: ref of the panel; `opener`: the button, which toggles it itself.
export function usePopover(panel, { anchor, opener, onClose, holding = false }) {
  // Placed again on every render, as what it shows changes its height.
  useLayoutEffect(() => placePopover(panel.current, anchor))
  useEffect(() => panel.current?.focus(), [panel])
  useEffect(() => {
    const lost = !document.activeElement || document.activeElement === document.body
    if (lost) panel.current?.focus()
  })
  useEffect(() => {
    if (holding) return undefined
    const outside = (event) => {
      const target = event.target
      const inside = panel.current?.contains(target) || opener?.contains(target)
      if (target instanceof Node && inside) return
      onClose()
    }
    document.addEventListener('pointerdown', outside, true)
    return () => document.removeEventListener('pointerdown', outside, true)
  }, [panel, onClose, opener, holding])
}
