const EMPTY_TEXT = '&nbsp;\n'

const textTokens = (text) => (text ? [{ type: 'text', raw: text, text }] : [])

// Whether `token` is a definition the note still needs, or that nothing refers to.
export function isKeptDefinition(token) {
  if (token?.type !== 'def') return false
  const { asInlineLink, asWritten } = token.findUses()
  return Boolean(asWritten || !asInlineLink)
}

// Kept definitions as paragraphs, joined with the text on the next line.
// Mirrors md-codec's `definitions_as_paragraphs`.
export function definitionsAsParagraphs(tokens) {
  if (!tokens.some(isKeptDefinition)) return tokens
  const result = []
  for (let at = 0; at < tokens.length; at += 1) {
    const token = tokens[at]
    if (!isKeptDefinition(token)) {
      result.push(token)
      continue
    }
    let { raw } = token
    while (!raw.endsWith('\n\n') && isKeptDefinition(tokens[at + 1])) {
      at += 1
      raw += tokens[at].raw
    }
    // Spaces around it stand apart, as a mark keeps none at its ends.
    const source = raw.trim()
    const [indent, trailing] = raw.split(source)
    const inline = [
      ...textTokens(indent),
      // Read as an image is, which is always text.
      { type: 'image', raw: source },
      ...textTokens(trailing.replace(/\n+$/, '')),
    ]
    if (!raw.endsWith('\n\n') && ['paragraph', 'text'].includes(tokens[at + 1]?.type)) {
      at += 1
      // A break leading a paragraph reads as nothing.
      const rest = tokens[at].tokens ?? []
      const start = rest.findIndex(({ type }) => type !== 'br')
      inline.push(...textTokens('\n'), ...(start < 0 ? [] : rest.slice(start)))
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

// The `&nbsp;` of an item without text apart from text right under it, which was a lettered
// list to the writer. Mirrors md-codec's `split_empty_text`.
function splitEmptyText(tokens) {
  const [first, ...others] = tokens
  if (!['paragraph', 'text'].includes(first?.type) || !first.raw.startsWith(EMPTY_TEXT)) {
    return tokens
  }
  const raw = first.raw.slice(EMPTY_TEXT.length)
  const [text, ...inline] = first.tokens ?? []
  if (!raw.trim() || !text) return tokens
  const rest = (source) =>
    source?.startsWith(EMPTY_TEXT) ? source.slice(EMPTY_TEXT.length).trimStart() : source
  const firstText = { ...text, raw: rest(text.raw), text: rest(text.text) }
  return [
    { type: 'paragraph', raw: '&nbsp;', tokens: [] },
    { ...first, raw, tokens: [firstText, ...inline] },
    ...others,
  ]
}

// A list item's tokens as its blocks.
export const itemBlocks = (tokens) =>
  splitEmptyText(definitionsAsParagraphs(tokens)).map(textAsParagraph)

// A container's body lexed as blocks. In a list item marked gives its paragraphs as bare
// text, which become paragraphs again.
export const blockTokens = (lexer, body) => lexer.blockTokens(body).map(textAsParagraph)

// A list item's blocks. Off the top level, a list of any number ends a paragraph.
export const itemTokens = (lexer, body) => lexer.itemBlockTokens(body).map(textAsParagraph)
