import { Node } from '@tiptap/core'

// `[[target]]`, `[[target#heading]]`, or `[[target|alias]]`.
export const WIKILINK_PATTERN = /^\[\[([^\]|\n]+)(?:\|([^\]\n]+))?\]\]/

// Inline atom linking to another note.
export const Wikilink = Node.create({
  name: 'wikilink',
  group: 'inline',
  inline: true,
  atom: true,
  selectable: true,

  addAttributes() {
    return {
      target: { default: '' },
      alias: { default: null },
    }
  },

  parseHTML() {
    return [
      {
        tag: 'a[data-wikilink]',
        getAttrs: (el) => ({
          target: el.getAttribute('data-wikilink'),
          alias: el.getAttribute('data-alias'),
        }),
      },
    ]
  },

  renderHTML({ node }) {
    return [
      'a',
      { 'data-wikilink': node.attrs.target, 'data-alias': node.attrs.alias, class: 'wikilink' },
      node.attrs.alias ?? node.attrs.target,
    ]
  },

  renderText({ node }) {
    return toWikilinkMarkdown(node.attrs)
  },

  markdownTokenizer: {
    name: 'wikilink',
    level: 'inline',
    start: (src) => src.indexOf('[['),
    tokenize: (src) => {
      const match = WIKILINK_PATTERN.exec(src)
      if (!match) {
        return undefined
      }
      return {
        type: 'wikilink',
        raw: match[0],
        target: match[1].trim(),
        alias: match[2]?.trim() ?? null,
      }
    },
  },

  parseMarkdown: (token, helpers) =>
    helpers.createNode('wikilink', { target: token.target, alias: token.alias }),

  renderMarkdown: (node) => toWikilinkMarkdown(node.attrs),
})

export function toWikilinkMarkdown({ target, alias }) {
  return alias ? `[[${target}|${alias}]]` : `[[${target}]]`
}
