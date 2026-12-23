import { INLINE_MATH_PATTERN } from './extensions/math.js'
import { WIKILINK_PATTERN } from './extensions/wikilink.js'

// Starts of tokens that may hold a backtick, and escapes.
const TOKEN_START = /[\\`<[$]/g
// marked's `blockSkip` without its code spans, which are hidden first.
const LINK_OR_TAG =
  /\[[^[\]`]*?\]\((?:\\[\s\S]|[^\\()]|\((?:\\[\s\S]|[^\\()])*\))*\)|<(?! )[^<>]*?>/g

const bracketMask = ({ length }) => `[${'a'.repeat(length - 2)}]`

// `src` with the parts emphasis must skip masked. Mirrors `mask` in md-codec's lexer/inline.rs.
// Replaces marked's own `masked` where that is wrong:
// - It pairs backticks after masking escapes, so a code span holding backticks or ending
//   in a backslash hides what follows.
// - An escaped emoji shortens it, shifting every later offset.
export function emphasisMask(lexer, src, masked) {
  if (!src.includes('`') && masked.length === src.length) {
    return masked
  }
  const { anyPunctuation } = lexer.tokenizer.rules.inline
  return hideCodeSpans(lexer.tokenizer, maskReferenceLinks(lexer, src))
    .replace(anyPunctuation, ({ length }) => '+'.repeat(length))
    .replace(LINK_OR_TAG, bracketMask)
}

function maskReferenceLinks({ tokens, tokenizer }, src) {
  const names = new Set(Object.keys(tokens.links ?? {}))
  if (names.size === 0) {
    return src
  }
  return src.replace(tokenizer.rules.inline.reflinkSearch, (match) =>
    names.has(match.slice(match.lastIndexOf('[') + 1, -1)) ? bracketMask(match) : match,
  )
}

// Hides the code spans the inline loop will read, and links, whose parts may hold backticks.
function hideCodeSpans(tokenizer, src) {
  // Reads links without lexing their labels.
  const probe = Object.assign(Object.create(tokenizer), {
    lexer: { state: {}, inlineTokens: () => [] },
  })
  let hidden = ''
  let pos = 0
  TOKEN_START.lastIndex = 0
  for (let start = TOKEN_START.exec(src); start; start = TOKEN_START.exec(src)) {
    const rest = src.slice(start.index)
    const [raw, hide] = tokenAt(probe, rest)
    hidden += src.slice(pos, start.index) + (hide ? `+${'a'.repeat(raw.length - 2)}+` : raw)
    pos = start.index + raw.length
    TOKEN_START.lastIndex = pos
  }
  return hidden + src.slice(pos)
}

// The token opening `src` as `[raw, hide]`, or the text to step over.
function tokenAt(probe, src) {
  const skip = (raw) => [raw ?? src[0], false]
  switch (src[0]) {
    case '\\':
      return skip(probe.escape(src)?.raw)
    case '<':
      return skip((probe.tag(src) ?? probe.autolink(src))?.raw)
    case '$':
      return skip(INLINE_MATH_PATTERN.exec(src)?.[0])
    case '`': {
      const code = probe.codespan(src)
      // An unclosed run is skipped whole: no shorter one starts inside it.
      return code ? [code.raw, true] : skip(/^`+/.exec(src)[0])
    }
    default: {
      const wikilink = WIKILINK_PATTERN.exec(src)?.[0]
      const link = wikilink ? undefined : probe.link(src)
      return link ? [link.raw, true] : skip(wikilink)
    }
  }
}
