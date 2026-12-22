import { ListItem, getListMarker } from '@tiptap/extension-list'
import { textAsParagraph } from './blockTokens.js'
import { HEADING_LINE } from './itemLines.js'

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
  orderedList: ['blockquote', 'table'],
}

function needsBlankLine(previous, block) {
  if (block.type === 'paragraph') return true
  // A list from `1.` ends a quote's or a table's text.
  const { start, type } = block.attrs ?? {}
  if (block.type === 'orderedList' && (start ?? 1) === 1 && !type) return false
  return BLANK_LINE_AFTER[block.type]?.includes(previous.type) ?? false
}

// A list item's blocks behind `prefix`, lines after the first indented by `indent`; the
// first block's only if `indentFirst`.
export function renderItem(node, h, prefix, { indent = h.indent(''), indentFirst = true } = {}) {
  const [first, ...blocks] = node.content
  const indented = (markdown) => markdown.replaceAll('\n', `\n${indent}`)
  const main = h.renderChildren([first])
  return blocks.reduce(
    (output, block, index) => {
      // A task's own text is one line to the reader, so a divider under it stays one.
      const underTaskText =
        index === 0 && node.type === 'taskItem' && block.type === 'horizontalRule'
      const gap = !underTaskText && needsBlankLine(node.content[index], block) ? '\n\n' : '\n'
      return `${output}${gap}${indent}${indented(h.renderChild(block, index + 1))}`
    },
    `${prefix}${indentFirst ? indented(main) : main}`,
  )
}

// List item that keeps every block it holds, and whose lines stay in the item.
export const CanonicalListItem = ListItem.extend({
  parseMarkdown(token, helpers) {
    const tokens = token.tokens?.map(textAsParagraph)
    // Upstream turns a leading heading into a paragraph; under an empty one it stays.
    const leading = tokens?.[0]?.type === 'heading' ? [{ type: 'paragraph', tokens: [] }] : []
    return this.parent({ ...token, tokens: tokens && [...leading, ...tokens] }, helpers)
  },

  renderMarkdown(node, h, ctx) {
    if (!node.content?.length) return ''
    const ordered = ctx?.parentType === 'orderedList'
    const { start, type } = ctx?.meta?.parentAttrs ?? {}
    const prefix = ordered ? getListMarker(type, (start || 1) - 1 + (ctx.index || 0)) : '- '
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
      if (second || (ctx?.level ?? 1) > 1) {
        return `${prefix}${EMPTY_ITEM_TEXT}${output.slice(prefix.length)}`
      }
    }
    // A bare `-` stays an empty item.
    return output === '- ' ? '-' : output
  },
})
