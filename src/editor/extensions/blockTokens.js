// Lexed text in a list item parses as a paragraph: as a bare text token, text after a block
// in a tight item kept its escapes literally. Its inline tokens fill in later, shared.
export const textAsParagraph = (token) =>
  token.type === 'text' && token.tokens ? { ...token, type: 'paragraph' } : token

// A container's body lexed as blocks. In a list item marked gives its paragraphs as bare
// text, which become paragraphs again.
export const blockTokens = (lexer, body) => lexer.blockTokens(body).map(textAsParagraph)

// A list item's blocks. Off the top level, a list of any number ends a paragraph.
export const itemTokens = (lexer, body) => lexer.itemBlockTokens(body).map(textAsParagraph)
