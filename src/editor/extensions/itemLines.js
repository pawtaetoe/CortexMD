import { opensTable } from '../tableRows.js'
import { ListMarkers, isNumber, markerLine } from './listMarkers.js'

// Line tests the ordered and task list tokenizers share. Mirrors md-codec's lexer/extensions.rs.

const TOGGLE_START = /^<details>[ \t]*\n<summary>.*?<\/summary>[ \t]*(?:\n|$)/
const COLUMN_WIDTHS = /^<!-- column-widths:(?: +(?:[0-9]+|-))+ -->[ \t]*$/
const FILE_EMBED = /^!\[\[[^\]|\n]+(?:\|[^\]\n]+)?\]\][ \t]*$/
const TASK_ITEM = /^\s*[-+*]\s+\[[ xX]\]\s+/
const BLOCK_MATH = /^\$\$[^$]+\$\$/
// A heading, bullet item, code fence or block math.
const BLOCK_START = /^(?:#{1,6}(?:\s|$)|[-+*]\s+|```|~~~|\$\$)/
const DIVIDER = /^(?:(?:-[ \t]*){3,}|(?:_[ \t]*){3,}|(?:\*[ \t]*){3,})$/

// Backticks after the opening run make it inline code.
export const FENCE_LINE = /^(?:`{3,}[^`\n]*$|~{3,})/

// A heading with text on its line.
export const HEADING_LINE = /^#{1,6}[^\S\n]+\S/

export const indentOf = (line) => line.length - line.trimStart().length

// `line` without its first `size` characters of leading whitespace, or all it has.
export const stripIndent = (line, size) => line.slice(Math.min(indentOf(line), size))

export const startsTable = (line, next) =>
  line.includes('|') && next !== undefined && opensTable(line, next)

const startsToggle = (line, next) =>
  line.startsWith('<details>') && next !== undefined && TOGGLE_START.test(`${line}\n${next}`)

// Whether `line`, above `next`, ends the text above it even where it is not set in.
export const endsLazyText = (line, next) =>
  BLOCK_START.test(line) || DIVIDER.test(line) || startsToggle(line, next)

// `startsBlock` for any block but an ordered list.
function startsOtherBlock(lines, at) {
  const line = lines[at]?.trimStart() ?? ''
  const next = lines[at + 1]
  return (
    BLOCK_START.test(line) ||
    // `---` under text stays text.
    (DIVIDER.test(line) && !line.startsWith('-')) ||
    line.startsWith('>') ||
    FILE_EMBED.test(line) ||
    startsTable(line, next) ||
    startsToggle(line, next?.trimStart()) ||
    (next !== undefined && COLUMN_WIDTHS.test(line))
  )
}

// Whether `src` starts with a block past the nesting cap opens none of. `rules` are marked's.
export function startsContainer(src, { blockquote, list }) {
  const lines = src.split('\n', 64)
  return (
    startsItem(lines, 0) !== false ||
    [blockquote, list, TASK_ITEM, TOGGLE_START, BLOCK_MATH].some((rule) => rule.test(src)) ||
    FILE_EMBED.test(lines[0]) ||
    (lines.length > 1 && COLUMN_WIDTHS.test(lines[0]))
  )
}

const isBlank = (line) => !line.trim()

// Whether `line` is a heading an empty item's marker line takes, where it reads as text.
const isHeading = (line) => HEADING_LINE.test(line.trimStart())

// Whether `item`, the marker line at `at`, has no text. A marker line that does not go on with
// its list may be that text.
function isEmptyItem(item, lines, at) {
  if (item.content) return item.content === '&nbsp;'
  const below = firstFilled(lines, at + 1)
  if (below === lines.length) return true
  const line = lines[below]
  const indent = indentOf(line)
  // Below a blank line, any indent sets text in.
  if (below > at + 1 && indent === 0) return true
  const setIn = indent > item.indent
  const next = markerLine(line)
  if (!next) return startsOtherBlock(lines, below) && !(setIn && isHeading(line))
  return (
    isNumber(next.marker) ||
    !next.content ||
    (!setIn && new ListMarkers(item.marker).goesOnWith(next.marker))
  )
}

// The first line at or after `at` with text, or `lines.length`.
function firstFilled(lines, at) {
  let next = at
  while (next < lines.length && isBlank(lines[next])) next += 1
  return next
}

// Whether an ordered item starts at `lines[at]`, or undefined if they end before that is clear.
// Any number starts one. Letters do only where the item is empty, holds more than text, or
// comes before the item with the next letter.
export function startsItem(lines, at) {
  const first = markerLine(lines[at] ?? '')
  if (!first) return false
  if (isNumber(first.marker) || isEmptyItem(first, lines, at)) return true
  // The text of a marker without any is on the lines below.
  let hasText = Boolean(first.content)
  if (!hasText) {
    const starts = startsItem(lines, firstFilled(lines, at + 1))
    if (starts !== false) return starts
  }
  const markers = new ListMarkers(first.marker)
  let afterBlank = false
  let nested
  for (let next = at + 1; next < lines.length; next += 1) {
    const line = lines[next]
    if (isBlank(line)) {
      afterBlank = true
      continue
    }
    const item = markerLine(line)
    if (indentOf(line) <= first.indent) {
      if (item) {
        const sameList = !afterBlank || item.delimiter === first.delimiter
        return sameList && markers.goesOnWith(item.marker)
      }
      if (afterBlank || endsLazyText(line, lines[next + 1])) return false
      hasText = true
      continue
    }
    if (afterBlank && hasText) return true
    const isText = !hasText && isHeading(line)
    afterBlank = false
    hasText = true
    if (item) {
      const goesOn = nested?.indent === item.indent && nested.markers.goesOnWith(item.marker)
      if (goesOn || isNumber(item.marker) || isEmptyItem(item, lines, next)) return true
      nested = { indent: item.indent, markers: new ListMarkers(item.marker) }
    } else if (!isText && startsOtherBlock(lines, next)) {
      return true
    }
  }
  return undefined
}

// Whether `lines[at]` starts a block that ends an ordered item's paragraph.
export const startsBlock = (lines, at) =>
  startsItem(lines, at) === true || startsOtherBlock(lines, at)
