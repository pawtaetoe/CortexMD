import { encodeHtmlEntities, resolveExtensions } from '@tiptap/core'
import { MarkdownManager } from '@tiptap/markdown'
import { trimEdgeWhitespace } from './edgeWhitespace.js'
import { emphasisMask } from './emphasisMask.js'
import { emStrong } from './emphasisTokenizer.js'
import { OpenBrackets, escapeInlineText } from './escapeMarkdownText.js'
import { createExtensions } from './extensions/index.js'
import { definitionsAsParagraphs } from './extensions/blockTokens.js'
import { blockquote } from './extensions/quoteTokenizer.js'
import { escapeLetters, listDelimiter } from './letteredLists.js'
import { isPlainLink } from './linkAddress.js'
import { opensTable, tableTokenizer } from './tableRows.js'

// Containers opened inside each other before the rest stays text, as md-codec's `MAX_NESTING`.
const MAX_NESTING = 100

const noMatch = () => undefined

// A `#` run ending a heading, which the parser would drop as its closing sequence.
const CLOSING_HASHES = /(\s)(#+)$/

const LINE_BREAK = /[ \t]*\n[ \t]*/g

// A code fence on a task item's marker line.
const FENCED_TASK = /^([^\S\n]*)([-+*]\s+\[[ xX]\]\s+)(`{3,}[^`\n]*(?=\n|$)|~{3,})/

// `raw` of a task item, its marker line without separators upstream's rule for it stops at,
// which would drop the text.
const withoutSeparators = (raw) =>
  raw.replace(/^[^\n]*/, (line) => line.replace(/[\u2028\u2029]/g, ' '))

// The label of the definition named by the reference link that opens `src`.
function referenceLabel({ reflink, nolink }, src) {
  const match = reflink.exec(src) ?? nolink.exec(src)
  return (match?.[2] || match?.[1])?.replace(/\s+/g, ' ').toLowerCase()
}

// marked's definition tokenizer `upstream`, with `findUses` for how references to it are saved.
// Repeated ones are kept, under a tag no reference names: marked drops them. So are one-word
// footnotes, which `[^1]` does not link to.
const definitionTokenizer = (upstream) =>
  function (src) {
    const token = upstream.call(this, src)
    if (!token) return token
    const { links } = this.lexer.tokens
    const { tag, href, title } = token
    // Another address under the same label is never referred to.
    const findUses = () =>
      links[tag]?.href === href && links[tag].title === title ? links[tag] : {}
    const isUnnamed = tag in links || tag.startsWith('^')
    return { ...token, findUses, tag: isUnnamed ? Symbol(tag) : tag }
  }

// Notes that `token` is saved as written, so the definitions named in it have to stay.
function noteWritten({ definition, tokens = [] }) {
  if (definition) definition.asWritten = true
  tokens.forEach(noteWritten)
}

const OPENING_TAG = /^<\s*([\w-]+)(?:\s|>|\/|$)/

// Notes the tokens from a tag up to its closing one, which upstream saves as written.
function noteHtmlPairs(tokens) {
  for (let at = 0; at < tokens.length; at += 1) {
    const { type, raw } = tokens[at]
    const [, name] = (type === 'html' && !raw.endsWith('/>') && OPENING_TAG.exec(raw)) || []
    if (!name) continue
    const closing = new RegExp(`^</\\s*${name}\\b`, 'i')
    const end = tokens.findIndex(
      (token, index) => index > at && token.type === 'html' && closing.test(token.raw),
    )
    if (end < 0) continue
    tokens.slice(at, end).forEach(noteWritten)
    at = end
  }
}

const NO_ESCAPE = /(?!)/

// marked's link tokenizer `upstream`, noting on the definition it refers to how it is saved.
// Its label keeps its escapes: marked drops those of brackets and reads `\[a\](b)` as a link.
const linkTokenizer = (upstream) =>
  function (src, links) {
    const { rules } = this
    if (rules.other.outputLinkReplace !== NO_ESCAPE) {
      rules.other = { ...rules.other, outputLinkReplace: NO_ESCAPE }
    }
    const token = upstream.call(this, src, links)
    // An unknown reference comes as text.
    if (!token || token.type === 'text') return token
    if (links) {
      token.definition = links[referenceLabel(rules.inline, src)]
      token.definition.asInlineLink ||= !isPlainLink(token)
    }
    if (isPlainLink(token)) noteWritten(token)
    return token
  }

const hasMark = (node, type) => Boolean(node?.marks?.some((mark) => mark.type === type))

// Emphasis opened inside each other before the rest stays text, as md-codec's `delimited`.
const nestingTokenizer = (upstream) =>
  function (...args) {
    const { state } = this.lexer
    const { emphasis = 0 } = state
    if (emphasis >= MAX_NESTING) return undefined
    state.emphasis = emphasis + 1
    try {
      return upstream.apply(this, args)
    } finally {
      state.emphasis = emphasis
    }
  }

// Replaces upstream's escape-everything pass with context-aware escaping.
// Overrides non-public methods: @tiptap/markdown is pinned and the fixture tests guard upgrades.
class CanonicalMarkdownManager extends MarkdownManager {
  #depth = 0
  // Of the text block being written.
  #brackets = new OpenBrackets()
  #beforeWikilink = new Set()
  // Whether text names a definition of the note being written.
  #startsReference
  // Links kept as text that stand as written, and each text right after one, by that link.
  #plainSources = new Set()
  #afterPlainLink = new Map()

  // On the marked instance, as upstream lexes the task items of a mixed list with its own lexer.
  constructor(options) {
    super(options)
    const { def, del, link, reflink, table } = this.markedInstance.Tokenizer.prototype
    this.markedInstance.use({
      tokenizer: {
        blockquote,
        emStrong: nestingTokenizer(emStrong),
        del: nestingTokenizer(del),
        def: definitionTokenizer(def),
        link: linkTokenizer(link),
        reflink: linkTokenizer(reflink),
        table: tableTokenizer(table),
      },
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
      const read = inlineTokens(src, tokens)
      if (Object.keys(lexer.tokens.links).length) noteHtmlPairs(read)
      return read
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
    // The table `src` starts with, and nothing after it.
    const tableText = (src) => {
      const [header, delimiter = ''] = src.split('\n', 2)
      return opensTable(header, delimiter)
        ? lexer.tokenizer.rules.block.table.exec(src)?.[0]
        : undefined
    }
    return { ...helpers, itemBlockTokens, attempt, inline, isParagraphContinuation, tableText }
  }

  // A mixed list's task items are read from `raw`: a code fence on the marker line moves to
  // its own line, under an empty first one. They know the definitions of the whole note.
  parseListToken(token) {
    const items = token.items?.map((item) => ({
      ...item,
      raw: item.raw && withoutSeparators(item.raw).replace(FENCED_TASK, '$1$2\n$1  $3'),
    }))
    const { lexer: upstream } = this.markedInstance
    this.markedInstance.lexer = (src) => {
      const lexer = this.createLexer()
      lexer.tokens.links = this.activeParseLexer.tokens.links
      return lexer.lex(src)
    }
    try {
      return super.parseListToken({ ...token, items })
    } finally {
      this.markedInstance.lexer = upstream
    }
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

  serialize(doc) {
    const labels = new Set()
    const collect = (node) => {
      if (node.type === 'text' && node.text.includes(']:') && hasMark(node, 'plainLink')) {
        const { links } = this.createLexer().lex(node.text)
        Object.keys(links).forEach((label) => labels.add(label))
      }
      node.content?.forEach(collect)
    }
    collect(doc)
    const { inline } = this.createLexer().tokenizer.rules
    this.#startsReference = (text) => labels.size > 0 && labels.has(referenceLabel(inline, text))
    return super.serialize(doc)
  }

  // Whether `source` still reads as nothing but links kept as text; edited text may not.
  #readsAsPlainLinks(source) {
    const lexer = this.createLexer()
    for (const { index } of source.matchAll(/\[/g)) {
      const label = referenceLabel(lexer.tokenizer.rules.inline, source.slice(index))
      if (label) lexer.tokens.links[label] = { href: 'plain:' }
    }
    const tokens = lexer.inlineTokens(source)
    return tokens.length > 0 && tokens.every(isPlainLink)
  }

  // Whether `source` still reads as nothing but definitions.
  #readsAsDefinitions(source) {
    const tokens = this.createLexer().lex(source)
    return tokens.length > 0 && tokens.every((token) => token.type === 'def')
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
        (leadsLines && this.#readsAsDefinitions(node.text))
      ) {
        this.#plainSources.add(node)
      }
      if (next?.type === 'text' && !next.marks?.length) {
        this.#afterPlainLink.set(next, { source: node.text, leadsParagraph })
      }
    })
  }

  renderNodes(children, ...args) {
    // Each kept link ends with its own node, so none crosses the marks that open next.
    const ownMark = (at) => (mark) =>
      mark.type === 'plainLink' ? { ...mark, attrs: { at } } : mark
    const nodes = Array.isArray(children)
      ? children.map((node, at) =>
          hasMark(node, 'plainLink') ? { ...node, marks: node.marks.map(ownMark(at)) } : node,
        )
      : children
    const outer = [this.#brackets, this.#beforeWikilink, this.#plainSources, this.#afterPlainLink]
    this.#notePlainLinks(nodes, args[0])
    this.#brackets = new OpenBrackets(this.#startsReference)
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
    if (node.type === 'paragraph') {
      const inItem = ['listItem', 'taskItem'].includes(parentNode?.type)
      // - An item escapes its own text.
      // - Only in an item does a list end a paragraph.
      return inItem && index === 0
        ? markdown
        : escapeLetters(markdown, parentNode, index, (at) => at === 0 || inItem)
    }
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
    // A rule opening the note as `---` would start frontmatter.
    return markdown ? `${markdown.replace(/^---(?=\n|$)/, '***')}\n` : ''
  }
}
