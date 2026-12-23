import { encodeHtmlEntities, resolveExtensions } from '@tiptap/core'
import { MarkdownManager } from '@tiptap/markdown'
import { trimEdgeWhitespace } from './edgeWhitespace.js'
import { emphasisMask } from './emphasisMask.js'
import { OpenBrackets, escapeInlineText } from './escapeMarkdownText.js'
import { createExtensions } from './extensions/index.js'
import { definitionsAsParagraphs } from './extensions/blockTokens.js'
import { blockquote } from './extensions/quoteTokenizer.js'
import { isPlainLink } from './linkAddress.js'
import { tableTokenizer } from './tableRows.js'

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

// marked's definition tokenizer `upstream`, except that a repeated definition of a link no app
// opens is kept, under a tag no reference names: marked drops it.
const definitionTokenizer = (upstream) =>
  function (src) {
    const token = upstream.call(this, src)
    const repeated = token && isPlainLink(token) && token.tag in this.lexer.tokens.links
    return repeated ? { ...token, tag: Symbol(token.tag) } : token
  }

const hasMark = (node, type) => Boolean(node?.marks?.some((mark) => mark.type === type))

// Replaces upstream's escape-everything pass with context-aware escaping.
// Overrides non-public methods: @tiptap/markdown is pinned and the fixture tests guard upgrades.
class CanonicalMarkdownManager extends MarkdownManager {
  #depth = 0
  // Of the text block being written.
  #brackets = new OpenBrackets()
  #beforeWikilink = new Set()
  // Links no app opens that stand as written, and each text right after one, by that link.
  #plainSources = new Set()
  #afterPlainLink = new Map()

  // On the marked instance, as upstream lexes the task items of a mixed list with its own lexer.
  constructor(options) {
    super(options)
    const { def, table } = this.markedInstance.Tokenizer.prototype
    this.markedInstance.use({
      tokenizer: { blockquote, def: definitionTokenizer(def), table: tableTokenizer(table) },
    })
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
    // `read`, dropping the text it queued when it finds nothing: a paragraph that goes on takes
    // the last one queued for its own.
    const attempt = (read) => {
      const { length } = lexer.inlineQueue
      const token = read()
      if (!token) lexer.inlineQueue.length = length
      return token
    }
    // Inline tokens that fill in later, once every link definition is known.
    const inline = (src) => lexer.inline(src)
    // The check makes a lexer of its own, which the shared tokenizer would go on filling.
    const isParagraphContinuation = (line) => {
      const continues = helpers.isParagraphContinuation(line)
      this.markedInstance.defaults.tokenizer.lexer = lexer
      return continues
    }
    return { ...helpers, itemBlockTokens, attempt, inline, isParagraphContinuation }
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

  parseTokens(tokens, ...args) {
    return super.parseTokens(definitionsAsParagraphs(tokens), ...args)
  }

  // An address without slashes in `<...>`, like `<tel:1>`, comes as a tag.
  parseInlineTokens(tokens) {
    return super.parseInlineTokens(
      tokens.map((token) =>
        token.type === 'html' && isPlainLink(token)
          ? { ...token, type: 'link', href: token.raw.slice(1, -1) }
          : token,
      ),
    )
  }

  // Whether `source` still reads as nothing but links no app opens; edited text may not.
  #readsAsPlainLinks(source) {
    const lexer = this.createLexer()
    const { reflink, nolink } = lexer.tokenizer.rules.inline
    for (const { index } of source.matchAll(/\[/g)) {
      const rest = source.slice(index)
      const match = reflink.exec(rest) ?? nolink.exec(rest)
      const tag = (match?.[2] || match?.[1])?.replace(/\s+/g, ' ').toLowerCase()
      if (tag) lexer.tokens.links[tag] = { href: 'plain:' }
    }
    const tokens = lexer.inlineTokens(source)
    return tokens.length > 0 && tokens.every(isPlainLink)
  }

  // Whether `source` still reads as nothing but definitions of such links.
  #readsAsPlainDefinitions(source) {
    const tokens = this.createLexer().lex(source)
    return tokens.length > 0 && tokens.every((token) => token.type === 'def' && isPlainLink(token))
  }

  // Whether `text` right after the reference link `link` would turn it into another link or,
  // at a paragraph's start, into a definition.
  #joinsReference({ source, leadsParagraph }, text) {
    if (!source.endsWith(']') || !/^[(:]/.test(text)) return false
    const { tokenizer } = this.createLexer()
    const joined = source + text
    return Boolean(
      tokenizer.link(joined) || (leadsParagraph && tokenizer.rules.block.def.test(joined)),
    )
  }

  #notePlainLinks(nodes, parent) {
    this.#plainSources = new Set()
    this.#afterPlainLink = new Map()
    if (!Array.isArray(nodes)) return
    nodes.forEach((node, index) => {
      if (node.type !== 'text' || !hasMark(node, 'plainLink')) return
      const next = nodes[index + 1]
      const leadsParagraph =
        parent?.type === 'paragraph' &&
        index <= 1 &&
        nodes.slice(0, index).every((before) => /^ *$/.test(before.text ?? '-'))
      const leadsLines = leadsParagraph && (!next || /^ *(?:\n|$)/.test(next.text ?? '-'))
      if (
        this.#readsAsPlainLinks(node.text) ||
        (leadsLines && this.#readsAsPlainDefinitions(node.text))
      ) {
        this.#plainSources.add(node)
      }
      if (next?.type === 'text' && !next.marks?.length) {
        this.#afterPlainLink.set(next, { source: node.text, leadsParagraph })
      }
    })
  }

  renderNodes(nodes, ...args) {
    const outer = [this.#brackets, this.#beforeWikilink, this.#plainSources, this.#afterPlainLink]
    this.#notePlainLinks(nodes, args[0])
    this.#brackets = new OpenBrackets()
    // A mark's closing delimiter would stand between.
    const opensWikilink = (node, index) =>
      nodes[index + 1]?.type === 'wikilink' && !node.marks?.length
    this.#beforeWikilink = new Set(Array.isArray(nodes) ? nodes.filter(opensWikilink) : [])
    try {
      return super.renderNodes(nodes, ...args)
    } finally {
      ;[this.#brackets, this.#beforeWikilink, this.#plainSources, this.#afterPlainLink] = outer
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
    if (this.#plainSources.has(node)) return text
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
    const escaped = escapeInlineText(
      encodeHtmlEntities(line),
      inLink,
      this.#brackets,
      beforeWikilink,
    )
    const link = this.#afterPlainLink.get(node)
    return link && this.#joinsReference(link, escaped) ? `\\${escaped}` : escaped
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
