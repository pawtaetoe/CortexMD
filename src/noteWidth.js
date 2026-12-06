// How wide notes are, for every note (docs/03 §4). Small is the old fixed width.
export const NOTE_WIDTHS = [
  { id: 's', label: 'Small', short: 'S', size: '45rem' },
  { id: 'm', label: 'Medium', short: 'M', size: '54rem' },
  { id: 'l', label: 'Large', short: 'L', size: '66rem' },
]
const DEFAULT_WIDTH = 'm'
const KEY = 'cortexmd.noteWidth'

// The chosen width's id, or Medium.
export function loadNoteWidth(storage = window.localStorage) {
  let id
  try {
    id = storage.getItem(KEY)
  } catch {
    // Storage blocked: the default.
  }
  return NOTE_WIDTHS.some((width) => width.id === id) ? id : DEFAULT_WIDTH
}

export function saveNoteWidth(id, storage = window.localStorage) {
  try {
    storage.setItem(KEY, id)
  } catch {
    // Storage full or blocked: the width holds until the app closes.
  }
}

// The CSS size for width `id`.
export function noteWidthSize(id) {
  return (NOTE_WIDTHS.find((width) => width.id === id) ?? NOTE_WIDTHS[1]).size
}
