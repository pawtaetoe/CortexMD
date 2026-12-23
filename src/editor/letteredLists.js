import { startsItem } from './extensions/itemLines.js'
import { ListMarkers, markerAt, markerLine } from './extensions/listMarkers.js'

const isFilled = (node) => node.type !== 'paragraph' || Boolean(node.content?.length)

// The blocks `parent` holds. A toggle's blocks render under the toggle itself.
const siblings = (parent) =>
  (parent?.type === 'details' ? parent.content?.[1] : parent)?.content ?? []

// Ordered lists right after each other alternate `1.` and `1)`, as one delimiter makes them
// one list. Empty paragraphs between them read back as nothing.
export function listDelimiter(parent, index = 0) {
  const before = siblings(parent).slice(0, index).filter(isFilled)
  const other = before.findLastIndex((node) => node.type !== 'orderedList')
  return (before.length - 1 - other) % 2 ? ')' : '.'
}

// `markdown` with each marker line as `rewrite` gives it.
export const withMarkerLines = (markdown, rewrite) =>
  markdown
    .split('\n')
    .map((line, at) => {
      const item = markerLine(line)
      return item ? rewrite(at, item, line) : line
    })
    .join('\n')

// The marker the block at `index` in `parent` starts with, as a line of its own.
function firstMarker(parent, index) {
  const block = siblings(parent)[index]
  if (block?.type === 'orderedList') {
    const { start, type } = block.attrs ?? {}
    return `${markerAt(type, start ?? 1)}${listDelimiter(parent, index)} x`
  }
  const text = block?.type === 'paragraph' ? block.content?.[0] : undefined
  const line = text?.type === 'text' && !text.marks?.length && markerLine(text.text.split('\n')[0])
  return line ? `${line.marker}${line.delimiter} x` : undefined
}

// Whether `line` after the block at `index` in `parent` goes on with it, as a lettered list.
function goesOnWith(parent, index, line) {
  const { type, attrs, content } = siblings(parent)[index] ?? {}
  return (
    type === 'orderedList' &&
    Boolean(attrs?.type && content?.length) &&
    line.delimiter === listDelimiter(parent, index) &&
    ListMarkers.upTo(attrs.type, attrs.start ?? 1, content.length - 1).goesOnWith(line.marker)
  )
}

// Escapes the lines of the paragraph at `index` in `parent` that would start a lettered list
// or go on with the one before it, where `mayStart` lets them. Text such as initials, which
// reads back as text, stays as it is. Mirrors md-codec's `escape_letters`.
export function escapeLetters(markdown, parent, index, mayStart) {
  const lines = markdown.split('\n')
  if (!lines.some(markerLine)) return markdown
  const blocks = siblings(parent)
  const after = firstMarker(
    parent,
    blocks.findIndex((node, at) => at > index && isFilled(node)),
  )
  const before = blocks.slice(0, index).findLastIndex(isFilled)
  const read = after ? [...lines, '', after] : lines
  return withMarkerLines(markdown, (at, item, line) => {
    // One without text always, as the text below a blank line may read apart from it.
    const standsEmpty = !item.content && !read[at + 1]?.trim()
    const goesOn = at === 0 && goesOnWith(parent, before, item)
    const starts = mayStart(at) && (goesOn || standsEmpty || startsItem(read, at))
    return starts ? line.replace(/^\s*\w+/, '$&\\') : line
  })
}
