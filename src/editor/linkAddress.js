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
// - a link with nothing to click, `[](address)`;
// - an image, loaded only when the reader asks (webImageView.js): that tells its server the
//   note was opened.
// Mirrors md-codec's `is_plain_link`.
export function isPlainLink({ type, href, raw, text }) {
  switch (type) {
    case 'html': {
      const [, address] = AUTOLINK.exec(raw) ?? []
      return address !== undefined && !isSafeHref(address)
    }
    case 'image':
      return true
    case 'link':
      return !text?.trim() || !isSafeHref(href)
    default:
      return false
  }
}
