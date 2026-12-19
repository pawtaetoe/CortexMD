import { ListItem } from '@tiptap/extension-list'

// Lexed text in an item parses as a paragraph: as a bare text token, text
// after a block in a tight item kept its escapes literally.
const textAsParagraph = (token) =>
  token.type === 'text' && token.tokens?.length > 0 ? { ...token, type: 'paragraph' } : token

// List item whose text keeps its escapes after a nested block, whose empty
// form stays a list item, and whose lines stay in the item.
export const CanonicalListItem = ListItem.extend({
  parseMarkdown(token, helpers) {
    return this.parent({ ...token, tokens: token.tokens?.map(textAsParagraph) }, helpers)
  },

  renderMarkdown(node, h, ctx) {
    const output = this.parent(node, h, ctx)
    // A lone `- ` line reads back as text; a bare `-` stays an empty item.
    if (output === '- ') {
      return '-'
    }
    // A bullet item's lazy lines can end it (after a line holding `#`), so its
    // first block is indented. Ordered items keep lazy lines in the item.
    if (ctx?.parentType === 'orderedList' || !node.content?.length) {
      return output
    }
    const mainLines = h.renderChildren([node.content[0]]).split('\n').length
    return output
      .split('\n')
      .map((line, index) => (index > 0 && index < mainLines ? h.indent(line) : line))
      .join('\n')
  },
})
