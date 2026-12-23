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

// Whether marked's `token` is a link, image or definition no app opens.
export function isPlainLink({ type, href, raw }) {
  if (type === 'html') {
    const [, address] = AUTOLINK.exec(raw) ?? []
    return address !== undefined && !isSafeHref(address)
  }
  return ['link', 'image', 'def'].includes(type) && !isSafeHref(href)
}
