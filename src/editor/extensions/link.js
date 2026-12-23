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
    const href = node.attrs?.href ?? ''
    const title = node.attrs?.title
    const destination = title
      ? `${linkDestination(href)} ${linkTitle(title)}`
      : linkDestination(href)
    return `[${h.renderChildren(node)}](${destination})`
  },
})
