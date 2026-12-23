import {
  ORDERED_LIST_MARKER_PATTERN,
  detectMarkerType,
  getListMarker,
  markerToStart,
} from '@tiptap/extension-list'

// Markers of ordered list lines: numbers, letters and roman numerals. Text that starts with
// initials, like `J. Kim`, looks the same, so letters make a list only as `startsItem` says.
// Mirrors md-codec's lexer/markers.rs.

const ITEM_LINE = new RegExp(`^(\\s*)(${ORDERED_LIST_MARKER_PATTERN})([.)])\\s+(.*)$`)

export const isNumber = (marker) => /^\d+$/.test(marker)

// `line` as an ordered item's marker line.
export function markerLine(line) {
  const [, space, marker, delimiter, content] = ITEM_LINE.exec(line) ?? []
  return marker && (isNumber(marker) || detectMarkerType(marker))
    ? { indent: space.length, marker, delimiter, content }
    : null
}

// The marker of the item at `position`, without its delimiter.
export const markerAt = (type, position) => getListMarker(type, position - 1, '')

// One or two letters as a position, `z` before `aa`.
const fromAlpha = (marker) =>
  [...marker.toLowerCase()].reduce(
    (position, letter) => position * 26 + letter.charCodeAt(0) - 96,
    0,
  )

// The markers of one list, read in order.
export class ListMarkers {
  // The first marker read as a letter where it is a roman numeral too, until the second item
  // tells which.
  #letter
  #position

  constructor(first) {
    this.type = detectMarkerType(first)
    this.start = markerToStart(first)
    this.#position = this.start
    const letterType = { i: 'a', I: 'A' }[this.type]
    if (letterType && first.length <= 2) {
      this.#letter = { type: letterType, start: fromAlpha(first) }
    }
  }

  // Those of a list from `start`, up to its item at `index`.
  static upTo(type, start, index) {
    const markers = new ListMarkers(markerAt(type, start))
    if (index > 0) {
      markers.advance(markerAt(type, start + 1))
      markers.#position = start + index
    }
    return markers
  }

  // `this`, or the same list read by letters, if its next marker is `marker`.
  #matching(marker) {
    if (!this.type) return isNumber(marker) ? this : undefined
    if (markerAt(this.type, this.#position + 1) === marker) return this
    return this.#letter && markerAt(this.#letter.type, this.#letter.start + 1) === marker
      ? this.#letter
      : undefined
  }

  goesOnWith(marker) {
    return this.#matching(marker) !== undefined
  }

  // Takes `marker` as the next item's, if it is: any number, or the next letter.
  advance(marker) {
    const list = this.#matching(marker)
    if (!list) return false
    if (list !== this) {
      this.type = list.type
      this.start = list.start
      this.#position = list.start
    }
    this.#letter = undefined
    this.#position += 1
    return true
  }
}
