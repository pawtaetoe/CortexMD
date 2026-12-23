import { Mark } from '@tiptap/core'

export const plainLinkNode = (token, h) => h.createTextNode(token.raw, [{ type: 'plainLink' }])

// Text holding the source of a link, image or definition, such as `[a](obsidian://b)`. It shows
// as plain text and is saved as written. Reads images, whose tokens no other extension takes.
export const PlainLink = Mark.create({
  name: 'plainLink',
  inclusive: false,
  markdownTokenName: 'image',

  parseHTML: () => [{ tag: 'span[data-plain-link]' }],

  renderHTML: () => ['span', { 'data-plain-link': '' }, 0],

  parseMarkdown: plainLinkNode,

  renderMarkdown: (node, h) => h.renderChildren(node),
})
