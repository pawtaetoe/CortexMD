import { INLINE_MATH_PATTERN } from './extensions/math.js'

// Backslash before `$` misparses upstream, so dollars use an entity.
const DOLLAR_ENTITY = '&#36;'
const ASCII_PUNCTUATION = /[!-/:-@[-`{-~]/
const ALPHANUMERIC = /[\p{L}\p{N}]/u
// `[` that would open a wikilink, link, reference, definition, or task box.
const LINK_LIKE_BRACKET = /^\[(?:\[|[^\]\n]*\][([:]|[ xX]\])/
// Line starts that would reparse as a heading, list, rule, or block math.
const BLOCK_START = /^(?:(#{1,6}|[-+*]|[-=]{3,})(?=\s|$)|(\d{1,9})([.)])(?=\s|$)|(\$\$))/

// Escapes only characters that would reparse as inline syntax.
// - Ambiguous positions (text node edges) escape, the safe direction.
// - Keeps agent-readable text like `[decision]` and `snake_case` clean.
export function escapeInlineText(text) {
  let escaped = ''
  for (let i = 0; i < text.length; i += 1) {
    escaped += escapeCharAt(text, i)
  }
  return escaped
}

// Escapes block-syntax lookalikes at the start of each paragraph line.
export function escapeBlockStarts(markdown) {
  return markdown
    .split('\n')
    .map((line) => line.replace(BLOCK_START, escapeBlockMarker))
    .join('\n')
}

function escapeBlockMarker(_match, marker, digits, delimiter, dollars) {
  if (dollars) {
    return `${DOLLAR_ENTITY}$`
  }
  // Ordered-list lookalikes escape the delimiter: `1\. text`.
  return digits ? `${digits}\\${delimiter}` : `\\${marker}`
}

function escapeCharAt(text, i) {
  const char = text[i]
  const prev = text[i - 1] ?? ''
  const next = text[i + 1] ?? ''
  switch (char) {
    case '*':
    case '`':
      return `\\${char}`
    case '\\':
      return next === '' || ASCII_PUNCTUATION.test(next) ? '\\\\' : char
    case '_':
      return ALPHANUMERIC.test(prev) && ALPHANUMERIC.test(next) ? char : '\\_'
    case '[':
      return LINK_LIKE_BRACKET.test(text.slice(i)) ? '\\[' : char
    case '~': {
      const hasPartner = text.indexOf('~', i + 1) !== -1 || text.lastIndexOf('~', i - 1) !== -1
      return hasPartner ? '\\~' : char
    }
    case '$':
      return INLINE_MATH_PATTERN.test(text.slice(i)) ? DOLLAR_ENTITY : char
    default:
      return char
  }
}
