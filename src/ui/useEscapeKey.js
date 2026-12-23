import { useEffect } from 'react'

// The overlays listening, oldest first: Esc closes only the newest.
const open = []

// Esc anywhere on the page calls `onEscape` while the caller is mounted and is the newest
// overlay using this hook. A key something else already took (a dialog, an editor menu) is
// left alone. `onEscape` should be stable.
export function useEscapeKey(onEscape) {
  useEffect(() => {
    const entry = { onEscape }
    open.push(entry)
    const onKey = (event) => {
      if (event.key !== 'Escape' || event.defaultPrevented || open.at(-1) !== entry) return
      event.preventDefault()
      onEscape()
    }
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('keydown', onKey)
      open.splice(open.indexOf(entry), 1)
    }
  }, [onEscape])
}
