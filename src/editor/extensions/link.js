import Link from '@tiptap/extension-link'
import { linkDestination, linkTitle } from '../escapeMarkdownText.js'

// Link whose href and title reparse as written, even with spaces, quotes or parentheses.
export const CanonicalLink = Link.extend({
  renderMarkdown(node, h) {
    const href = node.attrs?.href ?? ''
    const title = node.attrs?.title
    const destination = title
      ? `${linkDestination(href)} ${linkTitle(title)}`
      : linkDestination(href)
    return `[${h.renderChildren(node)}](${destination})`
  },
})
