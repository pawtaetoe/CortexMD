import Paragraph from '@tiptap/extension-paragraph'
import { escapeBlockStarts, escapeTableStarts } from '../escapeMarkdownText.js'
import { isPlainLink } from '../linkAddress.js'

// Paragraph whose lines never reparse as headings, lists, or rules.
export const CanonicalParagraph = Paragraph.extend({
  parseMarkdown(token, h) {
    const [only, ...others] = token.tokens ?? []
    // Upstream takes a lone image out of its paragraph.
    return only?.type === 'image' && !others.length && isPlainLink(only)
      ? h.createNode('paragraph', undefined, h.parseInline([only]))
      : this.parent(token, h)
  },

  renderMarkdown(node, h, ctx) {
    // A break leading a paragraph reads back as nothing.
    const content = node.content ?? []
    const start = content.findIndex((child) => child.type !== 'hardBreak')
    const rest = start < 0 ? [] : content.slice(start)
    const trimmed = rest.length === content.length ? node : { ...node, content: rest }
    const markdown = escapeBlockStarts(this.parent(trimmed, h, ctx))
    // An item escapes its own text, by how its list reads it.
    const isItemText = ctx?.index === 0 && ['listItem', 'taskItem'].includes(ctx.parentType)
    return isItemText ? markdown : escapeTableStarts(markdown)
  },
})
