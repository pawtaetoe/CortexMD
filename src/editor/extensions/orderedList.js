import {
  ORDERED_LIST_MARKER_PATTERN,
  OrderedList,
  detectMarkerType,
  markerToStart,
} from '@tiptap/extension-list'
import { isPlainDefinition, itemBlocks, itemTokens } from './blockTokens.js'
import { FENCE_LINE, HEADING_LINE, indentOf, startsTable, stripIndent } from './itemLines.js'

const ITEM_LINE = new RegExp(`^(\\s*)(${ORDERED_LIST_MARKER_PATTERN})([.)])\\s+(.*)$`)
const TOGGLE_START = /^<details>[ \t]*\n<summary>.*?<\/summary>[ \t]*(?:\n|$)/
const COLUMN_WIDTHS = /^<!-- column-widths:(?: +(?:[0-9]+|-))+ -->[ \t]*$/
const FILE_EMBED = /^!\[\[[^\]|\n]+(?:\|[^\]\n]+)?\]\][ \t]*$/
// A heading, bullet item, code fence or block math.
const BLOCK_START = /^(?:#{1,6}(?:\s|$)|[-+*]\s+|```|~~~|\$\$)/
const DIVIDER = /^(?:(?:-[ \t]*){3,}|(?:_[ \t]*){3,}|(?:\*[ \t]*){3,})$/
// Lines read at first; most lists are short, and the source runs to the end of the note.
const SCAN_LINES = 64

const matchItemLine = (line) => {
  const match = ITEM_LINE.exec(line)
  return match && (/^\d+$/.test(match[2]) || detectMarkerType(match[2])) ? match : null
}

const startsToggle = (line, next) =>
  line.startsWith('<details>') && next !== undefined && TOGGLE_START.test(`${line}\n${next}`)

// Whether `lines[at]` starts a block that ends an ordered item's paragraph.
const startsBlock = (lines, at) => {
  const line = lines[at]?.trimStart() ?? ''
  const next = lines[at + 1]
  return (
    BLOCK_START.test(line) ||
    // `---` under text stays text.
    (DIVIDER.test(line) && !line.startsWith('-')) ||
    matchItemLine(line) !== null ||
    line.startsWith('>') ||
    FILE_EMBED.test(line) ||
    startsTable(line, next) ||
    startsToggle(line, next?.trimStart()) ||
    (next !== undefined && COLUMN_WIDTHS.test(line))
  )
}

// A code fence or heading on an item's marker line, which starts the item with that block.
const opensWithBlock = (content) => FENCE_LINE.test(content) || HEADING_LINE.test(content)

// The items of the ordered list `lines` start with, and how many lines they take. A marker
// line indented past its item's own marker is that item's content. Another delimiter after a
// blank line starts another list, which is how the writer keeps two lists apart.
function collectItems(lines) {
  const items = []
  let listDelimiter
  let current = 0
  while (current < lines.length) {
    const match = matchItemLine(lines[current])
    if (!match) break
    const [line, { length: indent }, marker, delimiter, content] = match
    listDelimiter ??= delimiter
    if (delimiter !== listDelimiter && !lines[current - 1].trim()) break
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
      if (leading <= indent && matchItemLine(nextLine)) break
      if (
        leading === 0 &&
        (sawBlank ||
          blockFirst ||
          BLOCK_START.test(nextLine) ||
          DIVIDER.test(nextLine) ||
          startsToggle(nextLine, lines[next + 1]))
      ) {
        break
      }
      contentLines.push(stripIndent(nextLine, contentIndent))
    }
    items.push({ marker, contentLines, raw: lines.slice(current, next).join('\n') })
    current = next
  }
  return { items, consumed: current }
}

// `collectItems` for `src`, reading only the lines the list needs.
function itemsOf(src) {
  for (let count = SCAN_LINES; ; count *= 2) {
    const lines = src.split('\n', count)
    const list = collectItems(lines)
    if (list.consumed < count) return { ...list, raw: lines.slice(0, list.consumed).join('\n') }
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
  const lastItem = spaced && matchItemLine(`${blocks.slice(blocks.lastIndexOf('\n') + 1)} `)
  return lastItem && !lastItem[4] ? `${blocks} ` : blocks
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
      withLeadingParagraph(item, isPlainDefinition(token.items[index].tokens?.[0])),
    )
    return { ...list, content }
  },

  markdownTokenizer: {
    name: 'orderedList',
    level: 'block',
    start: () => -1,
    tokenize(src, _tokens, lexer) {
      const { items, raw } = itemsOf(src)
      if (!items.length) return undefined
      const { marker } = items[0]
      return {
        type: 'list',
        ordered: true,
        start: markerToStart(marker) || 1,
        typeMarker: detectMarkerType(marker),
        items: items.map((item) => itemToken(item, lexer)),
        raw,
      }
    },
  },
})
