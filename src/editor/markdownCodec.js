import { encodeHtmlEntities, resolveExtensions } from '@tiptap/core'
import { MarkdownManager } from '@tiptap/markdown'
import { trimEdgeWhitespace } from './edgeWhitespace.js'
import { emphasisMask } from './emphasisMask.js'
import { OpenBrackets, escapeInlineText } from './escapeMarkdownText.js'
import { createExtensions } from './extensions/index.js'

// Containers opened inside each other before the rest stays text, as md-codec's `MAX_NESTING`.
const MAX_NESTING = 100

const noMatch = () => undefined

// A `#` run ending a heading, which the parser would drop as its closing sequence.
const CLOSING_HASHES = /(\s)(#+)$/

// Replaces upstream's escape-everything pass with context-aware escaping.
// Overrides non-public methods: @tiptap/markdown is pinned and the fixture tests guard upgrades.
class CanonicalMarkdownManager extends MarkdownManager {
  #depth = 0
  // Of the text block being written.
  #brackets = new OpenBrackets()

  // - Past `MAX_NESTING`, quotes, lists and block extensions are not opened, as in md-codec.
  // - Emphasis skips code spans as they are read; `inlineTokens` masks before it recurses.
  createLexer() {
    const manager = this
    const lexer = super.createLexer()
    const blockTokens = lexer.blockTokens.bind(lexer)
    lexer.blockTokens = function (...args) {
      const { options, tokenizer } = this
      manager.#depth += 1
      if (manager.#depth > MAX_NESTING) {
        this.options = { ...options, extensions: { ...options.extensions, block: [] } }
        this.tokenizer = Object.assign(Object.create(tokenizer), {
          blockquote: noMatch,
          list: noMatch,
        })
      }
      try {
        return blockTokens(...args)
      } finally {
        manager.#depth -= 1
        this.options = options
        this.tokenizer = tokenizer
      }
    }
    const inlineTokens = lexer.inlineTokens.bind(lexer)
    let source = ''
    lexer.inlineTokens = (src, tokens) => {
      source = src
      return inlineTokens(src, tokens)
    }
    lexer.options = {
      ...lexer.options,
      hooks: { emStrongMask: (masked) => emphasisMask(lexer, source, masked) },
    }
    return lexer
  }

  renderNodes(...args) {
    const outer = this.#brackets
    this.#brackets = new OpenBrackets()
    try {
      return super.renderNodes(...args)
    } finally {
      this.#brackets = outer
    }
  }

  renderNodeToMarkdown(node, ...args) {
    const markdown = super.renderNodeToMarkdown(node, ...args)
    return node.type === 'heading' ? markdown.replace(CLOSING_HASHES, '$1\\$2') : markdown
  }

  encodeTextForMarkdown(text, node, parentNode) {
    const markTypes = (node.marks ?? []).map((mark) =>
      typeof mark === 'string' ? mark : mark.type,
    )
    const inCode =
      this.codeTypes.has(parentNode?.type) || markTypes.some((type) => this.codeTypes.has(type))
    if (inCode) {
      return text
    }
    const inLink = markTypes.includes('link')
    return escapeInlineText(encodeHtmlEntities(text), inLink, this.#brackets)
  }
}

// Converts note bodies (no frontmatter, no review block) to and from Tiptap JSON.
// Canonical body form ends with exactly one newline, or is empty.
export class MarkdownCodec {
  #manager = new CanonicalMarkdownManager({ extensions: resolveExtensions(createExtensions()) })

  parse(markdown) {
    return this.#manager.parse(markdown)
  }

  serialize(doc) {
    const markdown = this.#manager.serialize(trimEdgeWhitespace(doc)).replace(/\n+$/, '')
    return markdown ? `${markdown}\n` : ''
  }
}
