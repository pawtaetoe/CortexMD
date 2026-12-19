import { CodeBlockLowlight } from '@tiptap/extension-code-block-lowlight'
import { common, createLowlight } from 'lowlight'

// Pause after the last keystroke before redrawing a diagram.
const REDRAW_DELAY_MS = 300

const lowlight = createLowlight(common)

let mermaidReady = null
let diagramCount = 0

// Mermaid is large, so it loads on the first diagram. `strict` drops scripts and
// click handlers from diagram text.
function loadMermaid() {
  mermaidReady ??= import('mermaid').then(({ default: mermaid }) => {
    const dark = window.matchMedia?.('(prefers-color-scheme: dark)').matches
    mermaid.initialize({
      startOnLoad: false,
      securityLevel: 'strict',
      theme: dark ? 'dark' : 'neutral',
    })
    return mermaid
  })
  return mermaidReady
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
    this.#onSelection()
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
    this.#editor.off('selectionUpdate', this.#onSelection)
  }

  // Source shows while the caret is inside, or while there is nothing to draw.
  #onSelection = () => {
    const pos = this.#getPos()
    if (typeof pos !== 'number') return
    const { from, to } = this.#editor.state.selection
    const inside = from > pos && to < pos + this.#node.nodeSize
    this.dom.classList.toggle('is-editing', inside || !this.#node.textContent.trim())
  }

  #editSource() {
    const pos = this.#getPos()
    if (typeof pos === 'number') this.#editor.commands.focus(pos + 1 + this.#node.content.size)
  }

  async #draw() {
    const source = this.#node.textContent
    if (source === this.#drawn) return
    this.#drawn = source
    this.#onSelection()
    if (!source.trim()) {
      this.#diagram.replaceChildren()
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
      const { svg } = await mermaid.render(`mermaid-diagram-${diagramCount}`, source)
      // A newer edit started its own draw meanwhile.
      if (source !== this.#drawn) return
      this.#diagram.innerHTML = svg
      this.#diagram.setAttribute('aria-label', 'Diagram. Double-click to edit its source.')
      this.dom.classList.remove('has-error')
    } catch (error) {
      if (source !== this.#drawn) return
      const message = document.createElement('p')
      message.className = 'mermaid-error'
      message.textContent = `Couldn’t draw this diagram. ${error?.message ?? ''}`.trim()
      this.#diagram.replaceChildren(message)
      this.#diagram.removeAttribute('aria-label')
      this.dom.classList.add('has-error')
    }
  }
}

// Backticks one longer than any fence-like run opening a line of `code`, at least three,
// so no content line closes the block. Mirrors md-codec's `code_block_fence`.
function codeBlockFence(code) {
  const longest = code
    .split('\n')
    .reduce((most, line) => Math.max(most, /^ {0,3}(`*)/.exec(line)[1].length), 0)
  return '`'.repeat(Math.max(longest + 1, 3))
}

// Code blocks with syntax colours, and Mermaid blocks drawn as diagrams.
export const HighlightedCodeBlock = CodeBlockLowlight.configure({ lowlight }).extend({
  renderMarkdown(node, h) {
    const language = node.attrs?.language || ''
    const code = node.content ? h.renderChildren(node.content) : ''
    const fence = codeBlockFence(code)
    return `${fence}${language}\n${code}\n${fence}`
  },

  addNodeView() {
    return ({ node, editor, getPos }) => {
      if (node.attrs.language !== 'mermaid') return null
      return new MermaidView(node, editor, getPos)
    }
  },
})
