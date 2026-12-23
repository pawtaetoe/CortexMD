import Link from '@tiptap/extension-link'
import { linkDestination, linkTitle } from '../escapeMarkdownText.js'
import { isPlainLink, isSafeHref } from '../linkAddress.js'
import { plainLinkNode, withoutPlainLink } from './plainLink.js'

// Link whose href and title reparse as written, even with spaces, quotes or parentheses.
export const CanonicalLink = Link.extend({
  addOptions() {
    return { ...this.parent(), isAllowedUri: isSafeHref }
  },

  parseMarkdown(token, h) {
    if (isPlainLink(token)) return plainLinkNode(token, h)
    const link = this.parent(token, h)
    // The label's own escapes are gone by now, so a link inside one that has any may have been
    // written as text.
    return token.raw?.includes('\\[')
      ? { ...link, content: link.content.map(withoutPlainLink) }
      : link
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
