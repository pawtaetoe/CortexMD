import Blockquote from '@tiptap/extension-blockquote'

export const CALLOUT_KINDS = ['INFO', 'TIP', 'WARNING', 'ERROR']

// Header line, then any following `>` lines as the body.
const CALLOUT_PATTERN = /^> ?\[!([A-Za-z]+)\][ \t]*([^\n]*)(?:\n|$)((?:>[^\n]*(?:\n|$))*)/

// Obsidian-style `> [!KIND] Title` callout; reuses blockquote's `>` line rendering.
export const Callout = Blockquote.extend({
  name: 'callout',

  addAttributes() {
    return {
      kind: { default: 'INFO' },
      title: { default: '' },
    }
  },

  parseHTML() {
    return [
      {
        tag: 'aside[data-callout]',
        getAttrs: (el) => ({
          kind: el.getAttribute('data-callout'),
          title: el.getAttribute('data-title') ?? '',
        }),
      },
    ]
  },

  renderHTML({ node }) {
    return [
      'aside',
      { 'data-callout': node.attrs.kind, 'data-title': node.attrs.title },
      0,
    ]
  },

  // Blockquote's `>` input rule and shortcut must stay with blockquote.
  addInputRules() {
    return []
  },

  addKeyboardShortcuts() {
    return {}
  },

  addCommands() {
    return {
      setCallout:
        (kind = 'INFO') =>
        ({ commands }) =>
          commands.wrapIn(this.name, { kind }),
    }
  },

  markdownTokenizer: {
    name: 'callout',
    level: 'block',
    start: (src) => src.match(/^> ?\[!/m)?.index ?? -1,
    tokenize: (src, _tokens, lexer) => {
      const match = CALLOUT_PATTERN.exec(src)
      if (!match) {
        return undefined
      }
      const [raw, kind, title, bodyLines] = match
      const body = bodyLines
        .split('\n')
        .map((line) => line.replace(/^> ?/, ''))
        .join('\n')
      return {
        type: 'callout',
        raw,
        kind: kind.toUpperCase(),
        title: title.trim(),
        tokens: lexer.blockTokens(body),
      }
    },
  },

  parseMarkdown: (token, helpers) => {
    const parseBlockChildren = helpers.parseBlockChildren ?? helpers.parseChildren
    const children = parseBlockChildren(token.tokens ?? [])
    // Schema needs block+; a header-only callout gets an empty paragraph.
    const content = children.length ? children : [helpers.createNode('paragraph')]
    return helpers.createNode('callout', { kind: token.kind, title: token.title }, content)
  },

  renderMarkdown(node, h, ctx) {
    const header = `> [!${node.attrs.kind}]${node.attrs.title ? ` ${node.attrs.title}` : ''}`
    const isEmpty = (node.content ?? []).every(
      (child) => child.type === 'paragraph' && !child.content?.length,
    )
    if (isEmpty) {
      return header
    }
    return `${header}\n${this.parent(node, h, ctx)}`
  },
})
