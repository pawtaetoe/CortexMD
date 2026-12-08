import { IS_APPLE } from '../panels/palette.js'
import { isModShortcut } from '../ui/keys.js'

// The tab command a key press asks for (docs/03 §4 item 10), or null:
// - `{ kind: 'new' }`: Ctrl/⌘+T; `{ kind: 'reopen' }`: Ctrl/⌘+Shift+T;
// - `{ kind: 'close' }`: Ctrl/⌘+W;
// - `{ kind: 'step', step }`: Ctrl+Tab (1) and Ctrl+Shift+Tab (-1), on every platform;
// - `{ kind: 'number', number }`: Ctrl/⌘+1 to 9, by the physical digit key.
// Alt is never held, so the editor's Ctrl+Alt+1–6 headings and Ctrl+Shift+7–9 lists stay.
export function tabShortcut(event, apple = IS_APPLE) {
  // By the physical key too: with Shift, WebKitGTK reports GTK's ISO_Left_Tab, not 'Tab'.
  const tab = event.key === 'Tab' || event.code === 'Tab'
  if (tab && event.ctrlKey && !event.metaKey && !event.altKey) {
    return { kind: 'step', step: event.shiftKey ? -1 : 1 }
  }
  if (isModShortcut(event, 't', { apple })) return { kind: 'new' }
  if (isModShortcut(event, 't', { apple, shift: true })) return { kind: 'reopen' }
  if (isModShortcut(event, 'w', { apple })) return { kind: 'close' }
  const modifier = apple ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey
  const digit = /^Digit([1-9])$/.exec(event.code ?? '')?.[1]
  if (digit && modifier && !event.altKey && !event.shiftKey && !event.repeat) {
    return { kind: 'number', number: Number(digit) }
  }
  return null
}
