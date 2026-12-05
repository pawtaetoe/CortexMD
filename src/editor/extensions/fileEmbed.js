import { Node } from '@tiptap/core'

// Whole-line `![[file]]` or `![[file|Display Name]]`.
const EMBED_PATTERN = /^!\[\[([^\]|\n]+)(?:\|([^\]\n]+))?\]\][ \t]*(?:\n|$)/

// Block-level embedded attachment (image, PDF, or any file).
export const FileEmbed = Node.create({
  name: 'fileEmbed',
  group: 'block',
  atom: true,
  draggable: true,

  addAttributes() {
    return {
      src: { default: '' },
      name: { default: null },
    }
  },

  parseHTML() {
    return [
      {
        tag: 'div[data-file-embed]',
        getAttrs: (el) => ({
          src: el.getAttribute('data-file-embed'),
          name: el.getAttribute('data-name'),
        }),
      },
    ]
  },

  renderHTML({ node }) {
    return ['div', { 'data-file-embed': node.attrs.src, 'data-name': node.attrs.name }]
  },

  markdownTokenizer: {
    name: 'fileEmbed',
    level: 'block',
    start: (src) => src.match(/^!\[\[/m)?.index ?? -1,
    tokenize: (src) => {
      const match = EMBED_PATTERN.exec(src)
      if (!match) {
        return undefined
      }
      return {
        type: 'fileEmbed',
        raw: match[0],
        src: match[1].trim(),
        name: match[2]?.trim() ?? null,
      }
    },
  },

  parseMarkdown: (token, helpers) =>
    helpers.createNode('fileEmbed', { src: token.src, name: token.name }),

  renderMarkdown: (node) =>
    node.attrs.name ? `![[${node.attrs.src}|${node.attrs.name}]]` : `![[${node.attrs.src}]]`,
})
