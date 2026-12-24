import { OrderedList } from '@tiptap/extension-list'
import { isKeptDefinition, itemBlocks, itemTokens } from './blockTokens.js'
import {
  FENCE_LINE,
  HEADING_LINE,
  endsLazyText,
  indentOf,
  startsBlock,
  startsItem,
  stripIndent,
} from './itemLines.js'
import { ListMarkers, markerLine } from './listMarkers.js'

// Lines read at first; most lists are short, and the source runs to the end of the note.
const SCAN_LINES = 64

// A code fence or heading on an item's marker line, which starts the item with that block.
const opensWithBlock = (content) => FENCE_LINE.test(content) || HEADING_LINE.test(content)

// The ordered list `lines` start with, how many lines it takes, and whether the lines ran out
// before it was clear how one of them reads.
// - A marker line indented past its item's own marker is that item's content.
// - A lettered list goes on with its next letter only.
// - Another delimiter after a blank line starts another list, which is how the writer keeps
//   two lists apart.
function collectItems(lines) {
  const items = []
  let ranOut = false
  const starts = (at) => {
    const result = startsItem(lines, at)
    ranOut ||= result === undefined
    return result
  }
  if (!starts(0)) return { items, consumed: 0, ranOut }
  const first = markerLine(lines[0])
  const markers = new ListMarkers(first.marker)
  let current = 0
  while (current < lines.length) {
    const line = lines[current]
    const item = markerLine(line)
    if (!item) break
    const { indent, marker, delimiter, content } = item
    if (current > 0) {
      if (delimiter !== first.delimiter && !lines[current - 1].trim()) break
      if (!markers.advance(marker)) break
    }
    const blockFirst = opensWithBlock(content)
    // Marker, delimiter and one space.
    const contentIndent = blockFirst ? line.length - content.length : indent + marker.length + 2
    const contentLines = [content]
    let sawBlank = false
    let next = current + 1
    for (; next < lines.length; next += 1) {
      const nextLine = lines[next]
      if (!nextLine.trim()) {
        contentLines.push('')
        sawBlank = true
        continue
      }
      const leading = indentOf(nextLine)
      const nextItem = leading <= indent ? markerLine(nextLine) : null
      if (nextItem && (markers.goesOnWith(nextItem.marker) || starts(next))) break
      if (leading === 0 && (sawBlank || blockFirst || endsLazyText(nextLine, lines[next + 1]))) {
        break
      }
      contentLines.push(stripIndent(nextLine, contentIndent))
    }
    items.push({ contentLines, raw: lines.slice(current, next).join('\n') })
    current = next
  }
  return { items, markers, consumed: current, ranOut }
}

// `collectItems` for `src`, reading only the lines the list needs.
function itemsOf(src) {
  for (let count = SCAN_LINES; ; count *= 2) {
    const lines = src.split('\n', count)
    const list = collectItems(lines)
    if (lines.length < count || (list.consumed < count && !list.ranOut)) {
      return { ...list, raw: lines.slice(0, list.consumed).join('\n') }
    }
  }
}

// `lines` as Markdown, trimmed. A first block set in further moves back with all its lines.
function blockLines(lines) {
  const first = lines.findIndex((line) => line.trim())
  if (first < 0) return ''
  const shift = startsBlock(lines, first) ? indentOf(lines[first]) : 0
  const shifted = lines
    .slice(first)
    .map((line) => stripIndent(line, shift))
    .join('\n')
    .trimStart()
  const blocks = shifted.trimEnd()
  // An empty last item (`a. `) is text without its space.
  const spaced = /^[ \t]/.test(shifted.slice(blocks.length))
  const lastItem = spaced && markerLine(`${blocks.slice(blocks.lastIndexOf('\n') + 1)} `)
  return lastItem && !lastItem.content ? `${blocks} ` : blocks
}

function itemToken({ contentLines, raw }, lexer) {
  const end = contentLines.findIndex((line, at) =>
    at === 0 ? !line.trim() || opensWithBlock(line) : !line.trim() || startsBlock(contentLines, at),
  )
  const textLines = end < 0 ? contentLines : contentLines.slice(0, end)
  const text = textLines
    .map((line) => line.trimStart())
    .join('\n')
    .trim()
  const blocks = blockLines(contentLines.slice(textLines.length))
  return {
    type: 'list_item',
    raw,
    tokens: [
      ...(text ? [{ type: 'paragraph', raw: text, tokens: lexer.inline(text) }] : []),
      ...(blocks ? itemTokens(lexer, blocks) : []),
    ],
  }
}

// An empty item (`1.`) or one opening with a block still gets its leading paragraph, as
// bullet items do: the schema needs one and the writer expects it.
// A definition is no item text either.
const withLeadingParagraph = (item, defines) => {
  if (item.type !== 'listItem' || (item.content?.[0]?.type === 'paragraph' && !defines)) {
    return item
  }
  return { ...item, content: [{ type: 'paragraph', content: [] }, ...(item.content ?? [])] }
}

// Ordered list whose items hold any block: upstream reads a toggle, table or embed under an
// item's text as text, and takes every indented `1.` line, even in code, as a nested item.
export const CanonicalOrderedList = OrderedList.extend({
  parseMarkdown(token, helpers) {
    const items = token.items?.map((item) => ({
      ...item,
      tokens: item.tokens && itemBlocks(item.tokens),
    }))
    const list = this.parent({ ...token, items }, helpers)
    if (!list?.content) return list
    const content = list.content.map((item, index) =>
      withLeadingParagraph(item, isKeptDefinition(token.items[index].tokens?.[0])),
    )
    // Upstream takes 0 for no start.
    return token.start === 0
      ? { ...list, attrs: { ...list.attrs, start: 0 }, content }
      : { ...list, content }
  },

  markdownTokenizer: {
    name: 'orderedList',
    level: 'block',
    start: () => -1,
    tokenize(src, _tokens, lexer) {
      const { items, markers, raw } = itemsOf(src)
      if (!items.length) return undefined
      const longer = lexer.lazyList(src, raw)
      if (longer) return longer
      return {
        type: 'list',
        ordered: true,
        start: markers.start,
        typeMarker: markers.type,
        items: items.map((item) => itemToken(item, lexer)),
        raw,
      }
    },
  },
})
