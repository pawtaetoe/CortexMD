import { decodeHtmlEntities } from '@tiptap/core'

const SCHEME = /^([a-z][a-z0-9+.-]*):/i
const OPENABLE_SCHEMES = new Set(['http', 'https', 'mailto'])
// `<...>` around an address, which marked reads as a tag when it holds no slashes.
const AUTOLINK = /^<([a-z][a-z0-9+.-]{1,31}:[^\s<>]*)>$/i

// Whether a link to `href` may be opened: a web or mail address, or a relative one (docs/03
// §3, Untrusted Markdown). Mirrors md-codec's `is_safe_href`.
export function isSafeHref(href) {
  // As a browser reads it: entities decoded, no leading spaces, tabs or line breaks.
  let address = decodeHtmlEntities(href ?? '')
    .replaceAll('&colon;', ':')
    .replace(/&Tab;|&NewLine;|[\t\n\r]/g, '')
  while (address && address.charCodeAt(0) <= 0x20) address = address.slice(1)
  const [, scheme] = SCHEME.exec(address) ?? []
  return !scheme || OPENABLE_SCHEMES.has(scheme.toLowerCase())
}

// Whether marked's inline `token` is a link or image kept as text with the `plainLink` mark,
// and saved as written:
// - a link no app opens;
// - a reference to a definition `noteLongDefinitions` found (markdownCodec.js);
// - a link with nothing to click, `[](address)`;
// - a link whose address, or one inside it, no text would carry, `[$x$](address)`;
// - an image, loaded only when the reader asks (webImageView.js): that tells its server the
//   note was opened.
// Mirrors md-codec's `is_plain_link`.
export function isPlainLink(token) {
  const { type, href, raw, text } = token
  switch (type) {
    case 'html': {
      const [, address] = AUTOLINK.exec(raw) ?? []
      return address !== undefined && !isSafeHref(address)
    }
    case 'image':
      return true
    case 'link':
      return Boolean(
        token.definition?.tooLong || !text?.trim() || !isSafeHref(href) || losesAddress(token),
      )
    default:
      return false
  }
}

const FORMATTING = new Set(['strong', 'em', 'del', 'underline', 'reviewHighlight'])
const WITHOUT_MARKS = new Set(['inlineMath', 'wikilink', 'br'])

// Whether the text of `link` would not carry its address, or that of a link inside it: text
// keeps one address, and formulas and wikilinks keep none.
const losesAddress = (link) =>
  Boolean(link.tokens) &&
  (!link.tokens.some(carriesAddress) || link.tokens.some((token) => holdsOtherLink(token, link)))

function carriesAddress({ type, text, tokens }) {
  if (type === 'text') return Boolean(text.trim())
  return FORMATTING.has(type) ? tokens.some(carriesAddress) : !WITHOUT_MARKS.has(type)
}

// Whether `token` is or holds a link to elsewhere than `link`. An autolink shows its address.
function holdsOtherLink(token, link) {
  const { type, raw, href, title, tokens } = token
  if (FORMATTING.has(type)) return tokens.some((inner) => holdsOtherLink(inner, link))
  const isOther = href !== link.href || (title || null) !== (link.title || null)
  return type === 'link' && raw.startsWith('[') && isOther && !isPlainLink(token)
}
