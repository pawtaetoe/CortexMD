import Paragraph from '@tiptap/extension-paragraph'
import { escapeBlockStarts } from '../escapeMarkdownText.js'

// Paragraph whose lines never reparse as headings, lists, or rules.
export const CanonicalParagraph = Paragraph.extend({
  renderMarkdown(node, h, ctx) {
    // A break leading a paragraph reads back as nothing.
    const content = node.content ?? []
    const start = content.findIndex((child) => child.type !== 'hardBreak')
    const rest = start < 0 ? [] : content.slice(start)
    const trimmed = rest.length === content.length ? node : { ...node, content: rest }
    return escapeBlockStarts(this.parent(trimmed, h, ctx))
  },
})
