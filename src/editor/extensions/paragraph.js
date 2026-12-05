import Paragraph from '@tiptap/extension-paragraph'
import { escapeBlockStarts } from '../escapeMarkdownText.js'

// Paragraph whose lines never reparse as headings, lists, or rules.
export const CanonicalParagraph = Paragraph.extend({
  renderMarkdown(node, h, ctx) {
    return escapeBlockStarts(this.parent(node, h, ctx))
  },
})
