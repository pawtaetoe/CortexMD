import { encodeHtmlEntities, resolveExtensions } from '@tiptap/core'
import { MarkdownManager } from '@tiptap/markdown'
import { trimEdgeWhitespace } from './edgeWhitespace.js'
import { emphasisMask } from './emphasisMask.js'
import { OpenBrackets, escapeInlineText } from './escapeMarkdownText.js'
import { createExtensions } from './extensions/index.js'
import { blockquote } from './extensions/quoteTokenizer.js'

// Containers opened inside each other before the rest stays text, as md-codec's `MAX_NESTING`.
const MAX_NESTING = 100

const noMatch = () => undefined

// A `#` run ending a heading, which the parser would drop as its closing sequence.
const CLOSING_HASHES = /(\s)(#+)$/

const LINE_BREAK = /[ \t]*\n[ \t]*/g

// A code fence on a task item's marker line.
const FENCED_TASK = /^([^\S\n]*)([-+*]\s+\[[ xX]\]\s+)(`{3,}[^`\n]*(?=\n|$)|~{3,})/

// Ordered lists right after each other alternate `1.` and `1)`, as one delimiter makes them
// one list. Empty paragraphs between them read back as nothing.
function listDelimiter(parent, index = 0) {
  // A toggle's blocks render under the toggle itself.
  const { content = [] } = (parent?.type === 'details' ? parent.content?.[1] : parent) ?? {}
  const before = content
    .slice(0, index)
    .filter((node) => node.type !== 'paragraph' || node.content?.length)
  const other = before.findLastIndex((node) => node.type !== 'orderedList')
  return (before.length - 1 - other) % 2 ? ')' : '.'
}

// Replaces upstream's escape-everything pass with context-aware escaping.
// Overrides non-public methods: @tiptap/markdown is pinned and the fixture tests guard upgrades.
class CanonicalMarkdownManager extends MarkdownManager {
  #depth = 0
  // Of the text block being written.
  #brackets = new OpenBrackets()
  #beforeWikilink = new Set()

  // On the marked instance, as upstream lexes the task items of a mixed list with its own lexer.
  constructor(options) {
    super(options)
    this.markedInstance.use({ tokenizer: { blockquote } })
  }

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

  // `blockTokens` as marked lexes a list item's text.
  createTokenizerHelpers(lexer) {
    const helpers = super.createTokenizerHelpers(lexer)
    const itemBlockTokens = (src) => {
      const { top } = lexer.state
      lexer.state.top = false
      // Past the nesting cap items stay text, whose indent would drift on each save.
      const body = this.#depth >= MAX_NESTING ? src.replace(/^[^\S\n]+/gm, '') : src
      try {
        return lexer.blockTokens(body)
      } finally {
        lexer.state.top = top
      }
    }
    return { ...helpers, itemBlockTokens }
  }

  // A mixed list's task items are read from `raw`: a code fence on the marker line moves to
  // its own line, under an empty first one.
  parseListToken(token) {
    const items = token.items?.map((item) => ({
      ...item,
      raw: item.raw?.replace(FENCED_TASK, '$1$2\n$1  $3'),
    }))
    return super.parseListToken({ ...token, items })
  }

  renderNodes(nodes, ...args) {
    const outer = [this.#brackets, this.#beforeWikilink]
    this.#brackets = new OpenBrackets()
    // A mark's closing delimiter would stand between.
    const opensWikilink = (node, index) =>
      nodes[index + 1]?.type === 'wikilink' && !node.marks?.length
    this.#beforeWikilink = new Set(Array.isArray(nodes) ? nodes.filter(opensWikilink) : [])
    try {
      return super.renderNodes(nodes, ...args)
    } finally {
      ;[this.#brackets, this.#beforeWikilink] = outer
    }
  }

  renderNodeToMarkdown(node, parentNode, index, ...args) {
    if (node.type === 'orderedList') {
      const attrs = { ...node.attrs, delimiter: listDelimiter(parentNode, index) }
      return super.renderNodeToMarkdown({ ...node, attrs }, parentNode, index, ...args)
    }
    const markdown = super.renderNodeToMarkdown(node, parentNode, index, ...args)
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
    // A heading underlined with `---` may span lines; `#` headings hold one.
    const line = parentNode?.type === 'heading' ? text.replace(LINE_BREAK, ' ') : text
    const beforeWikilink = this.#beforeWikilink.has(node)
    return escapeInlineText(encodeHtmlEntities(line), inLink, this.#brackets, beforeWikilink)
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
