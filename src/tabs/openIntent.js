import { IS_APPLE } from '../panels/palette.js'

// Where a click asks a page to open (docs/03 §4 item 10): 'background' for Ctrl/⌘+click or
// a middle-click, 'foreground' with Shift held too, else undefined, the current tab.
export function tabIntent(event, apple = IS_APPLE) {
  const modifier = apple ? event.metaKey : event.ctrlKey
  if (event.button !== 1 && !modifier) return undefined
  return event.shiftKey ? 'foreground' : 'background'
}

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
