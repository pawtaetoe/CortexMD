import { Node } from '@tiptap/core'

// `[[target]]`, `[[target#heading]]`, or `[[target|alias]]`.
export const WIKILINK_PATTERN = /^\[\[([^\]|\n]+)(?:\|([^\]\n]+))?\]\]/

// Any link in a text that no backslash escapes.
const WIKILINKS = /(?<!\\)(?:\\\\)*(\[\[([^\]|\n]+)(?:\|([^\]\n]+))?\]\])/g

// `text` as text nodes and the links of `source`, the same text as written: as text they would
// be escaped, and no longer hidden from a guest. Mirrors md-codec's `with_wikilinks`.
export function withWikilinks(text, source = text) {
  const content = []
  let from = 0
  for (const { index, 0: match, 1: link, 2: target, 3: alias } of source.matchAll(WIKILINKS)) {
    if (!target.trim()) continue
    const end = index + match.length
    const start = end - link.length
    if (start > from) content.push({ type: 'text', text: text.slice(from, start) })
    const attrs = { target: target.trim(), alias: alias?.trim() ?? null }
    content.push({ type: 'wikilink', attrs })
    from = end
  }
  if (from < text.length) content.push({ type: 'text', text: text.slice(from) })
  return content
}

// Whether `text` holds a link.
export const holdsWikilink = (text) => withWikilinks(text).some(({ type }) => type === 'wikilink')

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
