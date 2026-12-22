// marked's blockquote tokenizer, except that a list only our tokenizers read ends the quote
// when lines follow it: marked re-lexes such a list with its own rules, finds none and throws.
// Mirrors md-codec's `blockquote`.
export function blockquote(src) {
  const [match] = this.rules.block.blockquote.exec(src) ?? []
  if (!match) return undefined
  let lines = match.replace(/\n+$/, '').split('\n')
  let raw = ''
  let text = ''
  const tokens = []
  while (lines.length) {
    const end = quotedEnd(lines, this.rules.other.blockquoteStart)
    const part = lines.slice(0, end).join('\n')
    lines = lines.slice(end)
    const partText = part
      .replace(this.rules.other.blockquoteSetextReplace, '\n    $1')
      .replace(this.rules.other.blockquoteSetextReplace2, '')
    raw = raw ? `${raw}\n${part}` : part
    text = text ? `${text}\n${partText}` : partText
    lexAtTop(this.lexer, partText, tokens)

    const last = tokens.at(-1)
    if (!lines.length || !last || last.type === 'code') break
    const isQuote = last.type === 'blockquote'
    if (!isQuote && last.type !== 'list') continue
    // Unquoted lines may go on with the nested quote or list.
    const source = `${last.raw}\n${lines.join('\n')}`
    const longer = isQuote ? this.blockquote(source) : this.list(source)
    if (!longer) break
    tokens[tokens.length - 1] = longer
    const inner = isQuote ? 'text' : 'raw'
    raw = raw.slice(0, raw.length - last.raw.length) + longer.raw
    text = text.slice(0, text.length - last[inner].length) + longer[inner]
    if (isQuote) break
    lines = source.slice(longer.raw.length).split('\n')
  }
  return { type: 'blockquote', raw, tokens, text }
}

// Where the unquoted lines after the first quoted ones start.
function quotedEnd(lines, quoteStart) {
  const first = lines.findIndex((line) => quoteStart.test(line))
  if (first < 0) return lines.length
  const end = lines.findIndex((line, at) => at > first && !quoteStart.test(line))
  return end < 0 ? lines.length : end
}

function lexAtTop(lexer, text, tokens) {
  const { top } = lexer.state
  lexer.state.top = true
  lexer.blockTokens(text, tokens, true)
  lexer.state.top = top
}
