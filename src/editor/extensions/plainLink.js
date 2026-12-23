import { Mark } from '@tiptap/core'
import { isPlainLink } from '../linkAddress.js'

// Text holding the source of a link no app opens, such as `[a](obsidian://b)`. It shows as
// plain text and is saved as written. Reads images too, whose tokens no other extension takes.
export const PlainLink = Mark.create({
  name: 'plainLink',
  inclusive: false,
  markdownTokenName: 'image',

  parseHTML: () => [{ tag: 'span[data-plain-link]' }],

  renderHTML: () => ['span', { 'data-plain-link': '' }, 0],

  parseMarkdown: (token, h) =>
    isPlainLink(token) ? plainLinkNode(token, h) : h.parseInline(token.tokens ?? []),

  renderMarkdown: (node, h) => h.renderChildren(node),
})

export const plainLinkNode = (token, h) => h.createTextNode(token.raw, [{ type: 'plainLink' }])

export const withoutPlainLink = (node) =>
  node.marks ? { ...node, marks: node.marks.filter(({ type }) => type !== 'plainLink') } : node
