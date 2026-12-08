// macOS and iOS, where ⌘ takes Ctrl's shortcuts.
export const IS_APPLE =
  typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)

// A key pressed while an input method is composing (CJK typing). WebKit reports the
// Enter that confirms a candidate with isComposing false but keyCode 229.
export function isComposing(event) {
  return event.nativeEvent.isComposing || event.keyCode === 229
}

// ⌘+`letter` on Apple platforms (`apple`), Ctrl+`letter` elsewhere, with Shift only when
// `shift`, and no Alt; non-Latin layouts fall back to the physical key, and held keys do
// not repeat it.
export function isModShortcut(event, letter, { apple, shift = false }) {
  const modifier = apple
    ? Boolean(event.metaKey) && !event.ctrlKey
    : Boolean(event.ctrlKey) && !event.metaKey
  const latin = /^[a-z]$/i.test(event.key)
  const matches = latin
    ? event.key.toLowerCase() === letter
    : event.code === `Key${letter.toUpperCase()}`
  return modifier && matches && !event.altKey && Boolean(event.shiftKey) === shift && !event.repeat
}
