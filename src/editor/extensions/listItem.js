import { ListItem } from '@tiptap/extension-list'

// Lexed text in an item parses as a paragraph: as a bare text token, text
// after a block in a tight item kept its escapes literally.
const textAsParagraph = (token) =>
  token.type === 'text' && token.tokens?.length > 0 ? { ...token, type: 'paragraph' } : token

// List item whose text keeps its escapes after a nested block.
export const CanonicalListItem = ListItem.extend({
  parseMarkdown(token, helpers) {
    return this.parent({ ...token, tokens: token.tokens?.map(textAsParagraph) }, helpers)
  },
})
