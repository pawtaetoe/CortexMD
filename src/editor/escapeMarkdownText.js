import { INLINE_MATH_PATTERN } from './extensions/math.js'

// Backslash before `$` misparses upstream, so dollars use an entity.
const DOLLAR_ENTITY = '&#36;'
const ASCII_PUNCTUATION = /[!-/:-@[-`{-~]/
const ALPHANUMERIC = /[\p{L}\p{N}]/u
// What a backslash escapes in a link destination or title.
const PUNCTUATION = /^[\p{P}\p{S}]$/u
// `[` that would open a wikilink, link, reference, definition, or task box.
const LINK_LIKE_BRACKET = /^\[(?:\[|[^\]\n]*\][([:]|[ xX]\])/
// Line starts that would reparse as a heading, list, rule, or block math.
const BLOCK_START = /^(?:(#{1,6}|[-+*]|[-=]{3,})(?=\s|$)|(\d{1,9})([.)])(?=\s|$)|(\$\$))/

// Escapes only characters that would reparse as inline syntax.
// - Ambiguous positions (text node edges) escape, the safe direction.
// - Keeps agent-readable text like `[decision]` and `snake_case` clean.
// - `inLink` escapes every bracket, so none ends a link label early.
export function escapeInlineText(text, inLink = false) {
  let escaped = ''
  for (let i = 0; i < text.length; i += 1) {
    escaped += escapeCharAt(text, i, inLink)
  }
  return escaped
}

// A link's href as its `(...)` destination, bracketed when bare would misparse.
export function linkDestination(href) {
  let depth = 0
  let balanced = true
  for (const char of href) {
    if (char === '(') depth += 1
    if (char === ')') {
      depth -= 1
      balanced &&= depth >= 0
    }
  }
  const bare =
    balanced && depth === 0 && !href.startsWith('<') && ![...href].some(breaksBareDestination)
  return bare ? escapeLinkPart(href, '') : `<${escapeLinkPart(href, '<>')}>`
}

// A link title, double-quoted.
export function linkTitle(title) {
  return `"${escapeLinkPart(title, '"')}"`
}

// Whitespace or a control character, which ends a bare destination.
function breaksBareDestination(char) {
  return /\s/.test(char) || char.charCodeAt(0) < 0x20
}

// Escapes `delimiters`, and each `\` the parser would otherwise drop.
function escapeLinkPart(text, delimiters) {
  const chars = [...text]
  return chars
    .map((char, i) => {
      const next = chars[i + 1]
      const readAsEscape = char === '\\' && (next === undefined || PUNCTUATION.test(next))
      return readAsEscape || delimiters.includes(char) ? `\\${char}` : char
    })
    .join('')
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

function escapeCharAt(text, i, inLink) {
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
    case ']':
      return inLink ? '\\]' : char
    case '[':
      return inLink || LINK_LIKE_BRACKET.test(text.slice(i)) ? '\\[' : char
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
