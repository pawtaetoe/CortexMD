// macOS and iOS, where ⌘ takes Ctrl's shortcuts.
export const IS_APPLE =
  typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)

// A key pressed while an input method is composing (CJK typing). WebKit reports the
// Enter that confirms a candidate with isComposing false but keyCode 229.
export function isComposing(event) {
  return event.nativeEvent.isComposing || event.keyCode === 229
}
