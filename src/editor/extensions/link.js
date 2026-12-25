import Link from '@tiptap/extension-link'
import { linkDestination, linkTitle } from '../escapeMarkdownText.js'
import { isPlainLink, isSafeHref } from '../linkAddress.js'
import { plainLinkNode } from './plainLink.js'

// Link whose href and title reparse as written, even with spaces, quotes or parentheses.
export const CanonicalLink = Link.extend({
  addOptions() {
    return { ...this.parent(), isAllowedUri: isSafeHref }
  },

  parseMarkdown(token, h) {
    return isPlainLink(token) ? plainLinkNode(token, h) : this.parent(token, h)
  },

  renderMarkdown(node, h) {
    return `[${h.renderChildren(node)}${linkEnd(node.attrs ?? {})}`
  },
})

// What follows the text of a link to `href`.
export function linkEnd({ href, title }) {
  const address = linkDestination(href ?? '')
  return `](${title ? `${address} ${linkTitle(title)}` : address})`
}
