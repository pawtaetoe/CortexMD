import { commands, InputRule, isNodeActive } from '@tiptap/core'
import { CodeBlockLowlight } from '@tiptap/extension-code-block-lowlight'
import { joinBackward, joinForward } from '@tiptap/pm/commands'
import { Plugin, TextSelection } from '@tiptap/pm/state'
import { joinPoint } from '@tiptap/pm/transform'
import { common, createLowlight } from 'lowlight'
import { setBlock, writeAsText } from '../codeText.js'
import { withoutMissingImages } from '../diagramImages.js'
import { REPLACED_DOCUMENT } from '../replaceDocument.js'

// Pause after the last keystroke before redrawing a diagram.
const REDRAW_DELAY_MS = 300

// Text without a bracket, quote or other break, which highlight.js reads in the square of its
// length.
const PLAIN_RUN = /[\p{L}\p{N}\s_*&:<>.$-]+/gu
// Most the squares of a block's runs may add up to, about half a second of colouring.
const MAX_RUN_SQUARES = 50_000_000

const colours = createLowlight(common)

function isQuickToColour(code) {
  const squares = [...code.matchAll(PLAIN_RUN)].map(([run]) => run.length ** 2)
  return squares.reduce((sum, square) => sum + square, 0) <= MAX_RUN_SQUARES
}

// Blocks that would freeze the page show without colours.
const lowlight = {
  ...colours,
  highlight: (language, code) =>
    isQuickToColour(code) ? colours.highlight(language, code) : { children: [] },
  highlightAuto: (code) => (isQuickToColour(code) ? colours.highlightAuto(code) : { children: [] }),
}

let mermaidReady = null
let diagramCount = 0
let darkScheme = null

// Mounted diagrams, redrawn when the OS switches between light and dark.
const liveDiagrams = new Set()

// - `strict` drops scripts and click handlers from diagram text.
// - Mermaid's own error drawing would stay on the page, over the note.
function configure(mermaid) {
  mermaid.initialize({
    startOnLoad: false,
    securityLevel: 'strict',
    suppressErrorRendering: true,
    theme: darkScheme?.matches ? 'dark' : 'neutral',
  })
}

// Mermaid is large, so it loads on the first diagram.
function loadMermaid() {
  mermaidReady ??= import('mermaid').then(({ default: mermaid }) => {
    configure(mermaid)
    return mermaid
  })
  return mermaidReady
}

// One listener for every diagram, set up by the first.
function followColourScheme() {
  if (darkScheme || !window.matchMedia) return
  darkScheme = window.matchMedia('(prefers-color-scheme: dark)')
  darkScheme.addEventListener('change', async () => {
    configure(await loadMermaid())
    for (const view of liveDiagrams) view.redraw()
  })
}

// Draws a ```` ```mermaid ```` block as its diagram, showing the source while the caret is
// in it (docs/03 §3). Double-clicking the diagram opens the source.
class MermaidView {
  #editor
  #getPos
  #node
  #diagram
  #timer = null
  #drawn = null
  #draws = 0
  #drawnOk = false

  constructor(node, editor, getPos) {
    this.#node = node
    this.#editor = editor
    this.#getPos = getPos
    this.dom = document.createElement('div')
    this.dom.className = 'mermaid-block'
    const pre = document.createElement('pre')
    this.contentDOM = document.createElement('code')
    this.contentDOM.className = 'language-mermaid'
    pre.append(this.contentDOM)
    this.#diagram = document.createElement('div')
    this.#diagram.className = 'mermaid-diagram'
    this.#diagram.contentEditable = 'false'
    this.#diagram.setAttribute('role', 'img')
    this.#diagram.addEventListener('dblclick', () => this.#editSource())
    this.dom.append(pre, this.#diagram)
    editor.on('selectionUpdate', this.#onSelection)
    editor.on('update', this.#label)
    this.#onSelection()
    followColourScheme()
    liveDiagrams.add(this)
    this.#draw()
  }

  // Draws again even when the source is unchanged, e.g. in the other colour scheme.
  redraw() {
    this.#drawn = null
    this.#draw()
  }

  update(node) {
    if (node.type !== this.#node.type || node.attrs.language !== 'mermaid') return false
    const changed = node.textContent !== this.#node.textContent
    this.#node = node
    if (changed) {
      clearTimeout(this.#timer)
      this.#timer = setTimeout(() => this.#draw(), REDRAW_DELAY_MS)
    }
    return true
  }

  // Only edits to the source text are the note's; class and diagram changes are the view's.
  ignoreMutation(mutation) {
    return mutation.type !== 'selection' && !this.contentDOM.contains(mutation.target)
  }

  destroy() {
    clearTimeout(this.#timer)
    liveDiagrams.delete(this)
    this.#editor.off('selectionUpdate', this.#onSelection)
    this.#editor.off('update', this.#label)
  }

  // Source shows while the caret is inside, or while there is nothing to draw.
  #onSelection = () => {
    const pos = this.#getPos()
    if (typeof pos !== 'number') return
    const { from, to } = this.#editor.state.selection
    const inside = from > pos && to < pos + this.#node.nodeSize
    this.dom.classList.toggle('is-editing', inside || !this.#node.textContent.trim())
  }

  // Only an editable note offers to open the source; read and comment links can't.
  #label = () => {
    if (!this.#drawnOk) {
      this.#diagram.removeAttribute('aria-label')
      return
    }
    const editable = this.#editor.isEditable
    this.#diagram.setAttribute(
      'aria-label',
      editable ? 'Diagram. Double-click to edit its source.' : 'Diagram',
    )
  }

  #editSource() {
    const pos = this.#getPos()
    if (typeof pos === 'number') this.#editor.commands.focus(pos + 1 + this.#node.content.size)
  }

  async #draw() {
    const source = this.#node.textContent
    if (source === this.#drawn) return
    this.#drawn = source
    const draw = ++this.#draws
    this.#onSelection()
    if (!source.trim()) {
      this.#diagram.replaceChildren()
      this.#showDrawn(false)
      return
    }
    // The first draw waits for Mermaid to load: hold the space so nothing below jumps.
    if (!this.#diagram.firstChild) {
      const loading = document.createElement('p')
      loading.className = 'mermaid-loading'
      loading.textContent = 'Drawing diagram…'
      this.#diagram.replaceChildren(loading)
    }
    try {
      const mermaid = await loadMermaid()
      diagramCount += 1
      const id = `mermaid-diagram-${diagramCount}`
      const { svg } = await withoutMissingImages(() => mermaid.render(id, source))
      // A newer edit or colour scheme started its own draw meanwhile.
      if (draw !== this.#draws) return
      this.#diagram.innerHTML = svg
      this.#showDrawn(true)
    } catch (error) {
      if (draw !== this.#draws) return
      const message = document.createElement('p')
      message.className = 'mermaid-error'
      message.textContent = `Couldn’t draw this diagram. ${error?.message ?? ''}`.trim()
      this.#diagram.replaceChildren(message)
      this.#showDrawn(false)
      this.dom.classList.add('has-error')
    }
  }

  #showDrawn(ok) {
    this.#drawnOk = ok
    if (ok) this.dom.classList.remove('has-error')
    this.#label()
  }
}

// One longer than any fence-like run opening a line of `code`, at least three, so no content
// line closes the block. Tildes only for a language with a backtick, which ends a fence of
// backticks. Mirrors md-codec's `code_block_fence`.
function codeBlockFence(code, language) {
  const mark = language.includes('`') ? '~' : '`'
  const opening = new RegExp(`^ {0,3}(${mark}*)`)
  const longest = code
    .split('\n')
    .reduce((most, line) => Math.max(most, opening.exec(line)[1].length), 0)
  return mark.repeat(Math.max(longest + 1, 3))
}

// Whether `tr`, an edit of `doc`, leaves the end of a source block in another block, which would
// save its links as plain text.
function losesSource(tr, doc) {
  if (!tr.docChanged || tr.getMeta(REPLACED_DOCUMENT)) return false
  let loses = false
  doc.descendants((node, pos) => {
    if (node.attrs.source && node.content.size) {
      const end = tr.mapping.mapResult(pos + node.nodeSize - 1, -1)
      loses ||= !end.deleted && !tr.doc.resolve(end.pos).parent.attrs.source
    }
    return !node.isTextblock
  })
  return loses
}

// Marks a source block on the clipboard: made anew for each page load, so no website's HTML can
// hold it and have its text saved as Markdown.
const SOURCE_KEY = crypto.getRandomValues(new Uint32Array(4)).join('-')

// `join`, a deletion at the caret with the block boundary at `cutAt($from)`, keeping the links
// of a text block joined to the code block before it, as their Markdown.
const joiningCode =
  (join, cutAt) =>
  ({ state, tr, dispatch }) => {
    const { empty, $from } = state.selection
    const cut = empty && $from.parent.isTextblock ? cutAt($from) : null
    const { nodeBefore, nodeAfter } = cut === null ? {} : tr.doc.resolve(cut)
    const takesText = nodeBefore?.type.spec.code && nodeAfter?.isTextblock
    if (!takesText || !writeAsText(tr, cut + 1)) return join(state, dispatch)
    tr.clearIncompatible(cut, nodeBefore.type).join(cut)
    tr.setSelection(TextSelection.create(tr.doc, cut - 1)).scrollIntoView()
    return true
  }

// The core's join of a list item with the next, which joins the code ending the one with the text
// block opening the other, keeping its links as their Markdown.
const joiningItems = (props) => {
  const { $from } = props.state.selection
  const cut = $from.parent.type.spec.code ? joinPoint(props.tr.doc, $from.pos, 1) : null
  const { nodeBefore, nodeAfter } = cut == null ? {} : props.tr.doc.resolve(cut)
  const takesText = nodeBefore?.lastChild === $from.parent && nodeAfter?.firstChild?.isTextblock
  if (takesText) writeAsText(props.tr, cut + 2)
  return commands.joinItemForward()(props)
}

// Upstream's input rule for a typed fence, keeping the links after it as their Markdown.
const keepingLinks = (rule) =>
  new InputRule({
    find: rule.find,
    undoable: rule.undoable,
    handler: (props) => {
      writeAsText(props.state.tr, props.range.from)
      return rule.handler(props)
    },
  })

// Code blocks with syntax colours, and Mermaid blocks drawn as diagrams.
export const HighlightedCodeBlock = CodeBlockLowlight.configure({ lowlight }).extend({
  // `source`: Markdown too much to show, saved as it is rather than in a fence.
  addAttributes() {
    return {
      ...this.parent?.(),
      source: {
        default: false,
        parseHTML: (element) => element.getAttribute('data-source') === SOURCE_KEY,
        renderHTML: ({ source }) => (source ? { 'data-source': SOURCE_KEY } : {}),
      },
    }
  },

  // Every key that joins blocks runs the core's `joinBackward`, `joinForward` or, in a list,
  // `joinItemForward`.
  addCommands() {
    const { name, parent } = this
    const upstream = parent()
    return {
      ...upstream,
      setCodeBlock:
        (attributes) =>
        ({ state, chain }) => {
          const set = setBlock(state.schema.nodes[name], attributes)
          return chain()
            .command((props) => set({ state: props.state }) || props.commands.clearNodes())
            .command(set)
            .run()
        },
      toggleCodeBlock: (attributes) => (props) =>
        isNodeActive(props.state, name, attributes)
          ? upstream.toggleCodeBlock(attributes)(props)
          : props.commands.setCodeBlock(attributes),
      joinBackward: () =>
        joiningCode(joinBackward, ($from) => ($from.parentOffset ? null : $from.before())),
      joinForward: () =>
        joiningCode(joinForward, ($from) => ($from.pos < $from.end() ? null : $from.after())),
      joinItemForward: () => joiningItems,
    }
  },

  addInputRules() {
    return this.parent().map(keepingLinks)
  },

  addProseMirrorPlugins() {
    const keepSource = new Plugin({
      filterTransaction: (tr, { doc }) => !losesSource(tr, doc),
    })
    return [...this.parent(), keepSource]
  },

  // Upstream drops a block whose fence is indented.
  parseMarkdown(token, helpers) {
    const block = this.parent({ ...token, raw: token.raw?.trimStart() }, helpers)
    return token.source ? { ...block, attrs: { ...block.attrs, source: true } } : block
  },

  renderMarkdown(node, h) {
    const language = node.attrs?.language || ''
    const code = node.content ? h.renderChildren(node.content) : ''
    if (node.attrs?.source) return code
    const fence = codeBlockFence(code, language)
    return `${fence}${language}\n${code}\n${fence}`
  },

  addNodeView() {
    return ({ node, editor, getPos }) => {
      if (node.attrs.language !== 'mermaid') return null
      return new MermaidView(node, editor, getPos)
    }
  },
})
