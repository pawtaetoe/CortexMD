import { ListItem, getListMarker } from '@tiptap/extension-list'
import { escapeTableStarts } from '../escapeMarkdownText.js'
import { escapeLetters, withMarkerLines } from '../letteredLists.js'
import { itemBlocks } from './blockTokens.js'
import { HEADING_LINE, startsItem } from './itemLines.js'

const EMPTY_ITEM_TEXT = '&nbsp;'

const isEmptyParagraph = (node) => node?.type === 'paragraph' && !node.content?.length

// Blocks that need a blank line before them right under these: a divider makes text above it a
// heading, and the others join the block above. Mirrors md-codec's `needs_blank_line`.
const BLANK_LINE_AFTER = {
  horizontalRule: ['paragraph', 'fileEmbed', 'blockMath'],
  blockquote: ['blockquote', 'callout', 'orderedList'],
  callout: ['blockquote', 'callout', 'orderedList'],
  fileEmbed: ['blockquote', 'table', 'bulletList', 'orderedList'],
  table: ['blockquote', 'table', 'bulletList', 'orderedList'],
  blockMath: ['blockquote', 'table', 'bulletList'],
}

// Markdown that starts a block right under a paragraph.
const ENDS_TEXT = /^ {0,3}(?:>|<details>|(?:[-+*]|\d{1,9}[.)])[ \t]+[^ \t\n])/

// Whether `node` is Markdown shown as code, as it is too much to show.
const isSource = (node) => node?.type === 'codeBlock' && Boolean(node.attrs?.source)

// Whether no line can continue `node`.
const isWholeBlock = (node) =>
  ['heading', 'codeBlock', 'horizontalRule'].includes(node?.type) && !isSource(node)

function needsBlankLine(previous, block) {
  if (isSource(previous)) return true
  if (isSource(block)) {
    const endsText = previous.type === 'paragraph' && ENDS_TEXT.test(block.content?.[0]?.text ?? '')
    return !endsText && !isWholeBlock(previous)
  }
  if (block.type === 'paragraph') return true
  if (block.type === 'orderedList') return orderedNeedsBlankLine(previous, block.attrs)
  return BLANK_LINE_AFTER[block.type]?.includes(previous.type) ?? false
}

// - Only a list from `1.` ends a quote's or a table's text.
// - A lettered list right under a bullet item's text is part of it.
// - A blank line and another delimiter keep two ordered lists apart.
function orderedNeedsBlankLine(previous, { start, type } = {}) {
  switch (previous.type) {
    case 'blockquote':
    case 'table':
      return (start ?? 1) !== 1 || Boolean(type)
    case 'bulletList':
      return Boolean(type) && !isWholeBlock(previous.content?.at(-1)?.content?.at(-1))
    default:
      return previous.type === 'orderedList'
  }
}

// Whether a block written as `markdown` reads back as nothing, so its indent would drift: an
// empty quote, or an empty paragraph in an ordered item. Between bullet items it is kept.
const readsBackEmpty = (block, markdown, ordered) =>
  isEmptyParagraph(block) ? ordered : /^[>\s]*$/.test(markdown)

// The text on the item `node`'s marker line, saved so that no line of it starts a list.
function itemText(node, text, ordered) {
  const markdown = escapeTableStarts(text, ordered || node.type === 'taskItem')
  // - The marker line's text starts a list in a bullet item only.
  // - A lettered list that is all of a bullet item reads as text.
  const onMarkerLine = !ordered && node.type !== 'taskItem'
  if (onMarkerLine && node.content.length === 1 && startsItem(markdown.split('\n'), 0)) {
    return markdown
  }
  return escapeLetters(markdown, node, 0, (at) => at > 0 || onMarkerLine)
}

// A list item's blocks behind `prefix`, lines after the first indented by `indent`; the
// first block's only if `indentFirst`, which bullet and task items set.
export function renderItem(node, h, prefix, { indent = h.indent(''), indentFirst = true } = {}) {
  const [first, ...blocks] = node.content
  const indented = (markdown) => markdown.replaceAll('\n', `\n${indent}`)
  const text = h.renderChildren([first])
  const main = first.type === 'paragraph' ? itemText(node, text, !indentFirst) : text
  // A marker line in an ordered item's text, not set in, would end the item.
  const setIn = (at, _item, line) => (at > 0 ? `${indent}${line}` : line)
  let output = `${prefix}${indentFirst ? indented(main) : withMarkerLines(main, setIn)}`
  let previous = first
  blocks.forEach((block, index) => {
    const markdown = h.renderChild(block, index + 1)
    if (readsBackEmpty(block, markdown, !indentFirst)) return
    // A task's own text is one line to the reader, so a divider under it stays one.
    const underTaskText =
      previous === first && node.type === 'taskItem' && block.type === 'horizontalRule'
    const gap = !underTaskText && needsBlankLine(previous, block) ? '\n\n' : '\n'
    output += `${gap}${indent}${indented(markdown)}`
    previous = block
  })
  return output
}

// List item that keeps every block it holds, and whose lines stay in the item.
export const CanonicalListItem = ListItem.extend({
  parseMarkdown(token, helpers) {
    const tokens = token.tokens && itemBlocks(token.tokens)
    // Upstream turns a leading heading into a paragraph; under an empty one it stays.
    const leading = tokens?.[0]?.type === 'heading' ? [{ type: 'paragraph', tokens: [] }] : []
    return this.parent({ ...token, tokens: tokens && [...leading, ...tokens] }, helpers)
  },

  renderMarkdown(node, h, ctx) {
    if (!node.content?.length) return ''
    const ordered = ctx?.parentType === 'orderedList'
    const { start, type, delimiter = '.' } = ctx?.meta?.parentAttrs ?? {}
    const prefix = ordered
      ? getListMarker(type, (start ?? 1) - 1 + (ctx.index || 0)).replace('.', delimiter)
      : '- '
    // A bullet item's lazy lines can end it (after a line holding `#`), so its first block is
    // indented. Ordered items keep lazy lines in the item.
    const output = renderItem(node, h, prefix, {
      indent: ordered ? ' '.repeat(prefix.length) : undefined,
      indentFirst: !ordered,
    })
    const [first, second] = node.content
    if (isEmptyParagraph(first)) {
      // A heading goes on the marker line, where it reads back the same.
      const blocks = output.slice(output.indexOf('\n')).trimStart()
      if (second?.type === 'heading' && HEADING_LINE.test(blocks)) return `${prefix}${blocks}`
      // A lone `- ` line reads back as text and drops the item.
      if (output !== prefix || (ctx?.level ?? 1) > 1) {
        return `${prefix}${EMPTY_ITEM_TEXT}${output.slice(prefix.length)}`
      }
    }
    // A bare `-` stays an empty item.
    return output === '- ' ? '-' : output
  },
})
