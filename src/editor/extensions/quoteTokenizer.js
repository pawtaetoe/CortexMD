// marked's blockquote tokenizer, except that:
// - A list only our tokenizers read ends the quote when lines follow it: marked re-lexes such
//   a list with its own rules, finds none and throws.
// - A line is read once however many quotes it goes on in, and `raw` is the quote's own source:
//   marked puts markers and text there twice for such lines.
// Mirrors md-codec's `blockquote`.
export function blockquote(src) {
  const { block, other } = this.rules
  const [match] = block.blockquote.exec(src) ?? []
  if (!match) return undefined
  const whole = match.replace(/\n+$/, '')
  if (this.lexer.lazy && whole.length === src.length) {
    return withLazyLines(this.lexer, src, (source) => this.blockquote(source))
  }
  const tokens = []
  let start = 0
  let end = 0
  while (start < whole.length) {
    const part = quotedPart(whole.slice(start), other.blockquoteStart)
    end = start + part.length
    const text = part
      .replace(other.blockquoteSetextReplace, '\n    $1')
      .replace(other.blockquoteSetextReplace2, '')
    lexAtTop(this.lexer, text, tokens, whole.slice(end + 1))

    const last = tokens.at(-1)
    if (!last) break
    end += last.lazyLength ?? 0
    last.lazyLength = 0
    if (last.type === 'code' || last.type === 'blockquote') break
    if (last.type === 'list' && !block.list.test(last.raw)) break
    start = last.type === 'list' ? end : end + 1
  }
  return { type: 'blockquote', raw: whole.slice(0, end), tokens }
}

// marked's list tokenizer `upstream`, which takes in the unquoted lines after a quote's text.
export const listTokenizer = (upstream) =>
  function (src) {
    if (this.lexer.lazy) {
      // Where the list ends, without reading what is in it.
      const outline = Object.create(this, {
        lexer: { value: { state: {}, blockTokens: () => [] } },
      })
      if (upstream.call(outline, src)?.raw.length === src.length) {
        return withLazyLines(this.lexer, src, (source) => this.list(source))
      }
    }
    return upstream.call(this, src)
  }

// What `read` makes of `src` and the unquoted lines after it, `lexer.lazy`. `lazyLength` is
// how much of them the token takes.
export function withLazyLines(lexer, src, read) {
  const { lazy } = lexer
  lexer.lazy = ''
  const token = read(lazy ? `${src}\n${lazy}` : src)
  lexer.lazy = lazy
  return { ...token, lazyLength: Math.max(0, token.raw.length - src.length) }
}

// The lines of `text` up to the first unquoted one after a quoted one.
function quotedPart(text, quoteStart) {
  const lines = text.split('\n')
  const first = lines.findIndex((line) => quoteStart.test(line))
  const end = lines.findIndex((line, at) => at > first && !quoteStart.test(line))
  return first < 0 || end < 0 ? text : lines.slice(0, end).join('\n')
}

function lexAtTop(lexer, text, tokens, lazy) {
  const { top } = lexer.state
  lexer.state.top = true
  lexer.blockTokens(text, tokens, true, lazy)
  lexer.state.top = top
}
