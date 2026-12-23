import { INLINE_MATH_PATTERN } from './extensions/math.js'
import { opensTable } from './tableRows.js'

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
// A line that makes the text above it a heading.
const UNDERLINE = /^( {0,3})(-+|=+)(?=[ \t]*$)/

// Unescaped `[` still open in a text block, across its text nodes.
export class OpenBrackets {
  #count = 0
  // The outermost one opens the block, so `]:` would make it a definition.
  #leadsBlock = false
  #pastStart = false

  // `startsReference`: whether text starting with `[` names a definition of the note.
  constructor(startsReference = () => false) {
    this.startsReference = startsReference
  }

  open(before) {
    if (this.#count === 0) {
      this.#leadsBlock = !this.#pastStart && !before.trim()
    }
    this.#count += 1
  }

  close() {
    this.#count = Math.max(0, this.#count - 1)
  }

  // Whether `]` before `next` would end a link or definition label.
  endsLabel(next) {
    return this.#count > 0 && (next === '(' || (next === ':' && this.#leadsBlock))
  }

  leave(text) {
    this.#pastStart ||= Boolean(text.trim())
  }
}

// Escapes only characters that would reparse as inline syntax.
// - Ambiguous positions (text node edges) escape, the safe direction.
// - Keeps agent-readable text like `[decision]` and `snake_case` clean.
// - `inLink` escapes every bracket, so none ends a link label early.
// - `brackets` carries over to the block's next text node.
// - `beforeWikilink` escapes a last `[`, which would join a wikilink right after the text.
export function escapeInlineText(
  text,
  inLink = false,
  brackets = new OpenBrackets(),
  beforeWikilink = false,
) {
  let escaped = ''
  for (let i = 0; i < text.length; i += 1) {
    escaped +=
      beforeWikilink && i === text.length - 1 && text[i] === '['
        ? '\\['
        : escapeCharAt(text, i, inLink, brackets)
  }
  brackets.leave(text)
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
    .map((line, at) =>
      at > 0 && UNDERLINE.test(line)
        ? line.replace(UNDERLINE, '$1\\$2')
        : line.replace(BLOCK_START, escapeBlockMarker),
    )
    .join('\n')
}

// Escapes each delimiter row that would make the line above it a table's header.
// `inItemText`: the text of an ordered or task item, where only a line with a pipe below the
// first starts one.
export function escapeTableStarts(markdown, inItemText = false) {
  const lines = markdown.split('\n')
  const startsTable = (at) =>
    at > 0 &&
    (!inItemText || (at > 1 && lines[at - 1].includes('|'))) &&
    opensTable(lines[at - 1], lines[at])
  return lines.map((line, at) => (startsTable(at) ? line.replace(/^ */, '$&\\') : line)).join('\n')
}

function escapeBlockMarker(_match, marker, digits, delimiter, dollars) {
  if (dollars) {
    return `${DOLLAR_ENTITY}$`
  }
  // Ordered-list lookalikes escape the delimiter: `1\. text`.
  return digits ? `${digits}\\${delimiter}` : `\\${marker}`
}

function escapeCharAt(text, i, inLink, brackets) {
  const char = text[i]
  const prev = text[i - 1] ?? ''
  const next = text[i + 1] ?? ''
  switch (char) {
    case '*':
    case '`':
      return `\\${char}`
    case '\\':
      // Before a line end it would be a hard break.
      return next === '' || next === '\n' || ASCII_PUNCTUATION.test(next) ? '\\\\' : char
    case '_':
      return ALPHANUMERIC.test(prev) && ALPHANUMERIC.test(next) ? char : '\\_'
    case ']':
      // Would end an earlier `[` as a link or definition label.
      if (inLink || brackets.endsLabel(next)) {
        return '\\]'
      }
      brackets.close()
      return char
    case '[':
      if (
        inLink ||
        LINK_LIKE_BRACKET.test(text.slice(i)) ||
        brackets.startsReference(text.slice(i))
      ) {
        return '\\['
      }
      brackets.open(text.slice(0, i))
      return char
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
