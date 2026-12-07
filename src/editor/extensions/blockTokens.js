// A container's body lexed as blocks. In a list item marked gives its paragraphs as bare
// text, which become paragraphs again; their inline tokens fill in later, shared.
export const blockTokens = (lexer, body) =>
  lexer
    .blockTokens(body)
    .map((token) => (token.type === 'text' ? { ...token, type: 'paragraph' } : token))
