import { IS_APPLE } from '../ui/keys.js'

// Where a click asks a page to open (docs/03 §4 item 10): 'background' for Ctrl/⌘+click or
// a middle-click, 'foreground' with Shift held too, else undefined, the current tab.
export function tabIntent(event, apple = IS_APPLE) {
  const modifier = apple ? event.metaKey : event.ctrlKey
  if (event.button !== 1 && !modifier) return undefined
  return event.shiftKey ? 'foreground' : 'background'
}

// A primary click with no modifier: the page opens here, so a link's own navigation can wait.
export const isPlainClick = (event) =>
  event.button === 0 && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey

// A page link's handlers, calling `open(intent)` on a click or a middle-click; a middle
// press neither scrolls nor pastes.
export function openOnClick(open) {
  return {
    onClick: (event) => open(tabIntent(event)),
    onAuxClick: (event) => {
      if (event.button !== 1) return
      event.preventDefault()
      open(tabIntent(event))
    },
    onMouseDown: (event) => {
      if (event.button === 1) event.preventDefault()
    },
  }
}
