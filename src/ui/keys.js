// A key pressed while an input method is composing (CJK typing). WebKit reports the
// Enter that confirms a candidate with isComposing false but keyCode 229.
export function isComposing(event) {
  return event.nativeEvent.isComposing || event.keyCode === 229
}
