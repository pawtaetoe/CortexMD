import { isPlainLink } from '../linkAddress.js'

const textTokens = (text) => (text ? [{ type: 'text', raw: text, text }] : [])

export const isPlainDefinition = (token) => token?.type === 'def' && isPlainLink(token)

// Definitions of links no app opens as paragraphs, joined with the text on the next line.
// Mirrors md-codec's `definitions_as_paragraphs`.
export function definitionsAsParagraphs(tokens) {
  if (!tokens.some(isPlainDefinition)) return tokens
  const result = []
  for (let at = 0; at < tokens.length; at += 1) {
    const token = tokens[at]
    if (!isPlainDefinition(token)) {
      result.push(token)
      continue
    }
    let { raw } = token
    while (!raw.endsWith('\n\n') && isPlainDefinition(tokens[at + 1])) {
      at += 1
      raw += tokens[at].raw
    }
    // Spaces around it stand apart, as a mark keeps none at its ends.
    const source = raw.trim()
    const [indent, trailing] = raw.split(source)
    const inline = [
      ...textTokens(indent),
      { ...token, type: 'link', raw: source },
      ...textTokens(trailing.replace(/\n+$/, '')),
    ]
    if (!raw.endsWith('\n\n') && ['paragraph', 'text'].includes(tokens[at + 1]?.type)) {
      at += 1
      inline.push(...textTokens('\n'), ...(tokens[at].tokens ?? []))
      raw += tokens[at].raw
    }
    result.push({ type: 'paragraph', raw, text: raw, tokens: inline })
  }
  return result
}

// Lexed text in a list item parses as a paragraph: as a bare text token, text after a block
// in a tight item kept its escapes literally. Its inline tokens fill in later, shared.
const textAsParagraph = (token) =>
  token.type === 'text' && token.tokens ? { ...token, type: 'paragraph' } : token

// A list item's tokens as its blocks.
export const itemBlocks = (tokens) => definitionsAsParagraphs(tokens).map(textAsParagraph)

// A container's body lexed as blocks. In a list item marked gives its paragraphs as bare
// text, which become paragraphs again.
export const blockTokens = (lexer, body) => lexer.blockTokens(body).map(textAsParagraph)

// A list item's blocks. Off the top level, a list of any number ends a paragraph.
export const itemTokens = (lexer, body) => lexer.itemBlockTokens(body).map(textAsParagraph)
