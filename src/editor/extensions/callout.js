import Blockquote from '@tiptap/extension-blockquote'
import { Selection } from '@tiptap/pm/state'
import { createElement } from 'react'
import { flushSync } from 'react-dom'
import { createRoot } from 'react-dom/client'
import { BlockMenu } from '../components/BlockMenu.jsx'
import { blockTokens } from './blockTokens.js'

export const CALLOUT_KINDS = ['INFO', 'TIP', 'WARNING', 'ERROR']

const KIND_LABELS = { INFO: 'Info', TIP: 'Tip', WARNING: 'Warning', ERROR: 'Error' }

// Stroke icons on a 24-unit grid, drawn in the kind's accent colour.
const KIND_ICONS = {
  INFO: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
  TIP: '<path d="M9 18h6M10 21h4M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0 0 12 3z"/>',
  WARNING: '<path d="M12 3.5 2.5 20h19zM12 10v4M12 17h.01"/>',
  ERROR: '<circle cx="12" cy="12" r="9"/><path d="m9 9 6 6M15 9l-6 6"/>',
}

// Other kinds written by hand or by agents (`[!NOTE]`) keep their name, with Info's icon.
const labelOf = (kind) => KIND_LABELS[kind] ?? kind.charAt(0) + kind.slice(1).toLowerCase()

// Header line, then any following `>` lines as the body.
const CALLOUT_PATTERN = /^> ?\[!([A-Za-z]+)\][ \t]*([^\n]*)(?:\n|$)((?:>[^\n]*(?:\n|$))*)/

// A callout with a header showing its kind and title, both editable (docs/03 §3): the
// kind from a menu on its icon, the title as plain text. Both are node attributes, so
// changes undo and save like any edit.
class CalloutView {
  #editor
  #getPos
  #node
  #kindButton
  #icon
  #title
  #menu = null

  constructor(node, editor, getPos) {
    this.#node = node
    this.#editor = editor
    this.#getPos = getPos
    this.dom = document.createElement('aside')
    const header = document.createElement('div')
    header.className = 'callout-header'
    header.contentEditable = 'false'
    this.#kindButton = document.createElement('button')
    this.#kindButton.type = 'button'
    this.#kindButton.className = 'callout-kind'
    this.#kindButton.setAttribute('aria-haspopup', 'menu')
    this.#kindButton.setAttribute('aria-expanded', 'false')
    this.#icon = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
    this.#icon.setAttribute('viewBox', '0 0 24 24')
    this.#icon.setAttribute('aria-hidden', 'true')
    this.#kindButton.append(this.#icon)
    this.#kindButton.addEventListener('click', () => this.#toggleKinds())
    this.#title = document.createElement('input')
    this.#title.type = 'text'
    this.#title.className = 'callout-title'
    this.#title.setAttribute('aria-label', 'Callout title')
    this.#title.addEventListener('input', () => this.#setAttrs({ title: this.#title.value }))
    this.#title.addEventListener('keydown', (event) => this.#titleKey(event))
    header.append(this.#kindButton, this.#title)
    this.contentDOM = document.createElement('div')
    this.contentDOM.className = 'callout-body'
    this.dom.append(header, this.contentDOM)
    editor.on('update', this.#showAccess)
    this.#show()
  }

  update(node) {
    if (node.type !== this.#node.type) return false
    this.#node = node
    this.#show()
    return true
  }

  // The header is the view's own: ProseMirror leaves its clicks and keys alone.
  stopEvent(event) {
    return !this.contentDOM.contains(event.target)
  }

  ignoreMutation(mutation) {
    return mutation.type !== 'selection' && !this.contentDOM.contains(mutation.target)
  }

  destroy() {
    this.#editor.off('update', this.#showAccess)
    this.#closeKinds(false)
  }

  #show() {
    const { kind, title } = this.#node.attrs
    this.dom.dataset.callout = kind
    this.#icon.innerHTML = KIND_ICONS[kind] ?? KIND_ICONS.INFO
    this.#title.placeholder = labelOf(kind)
    this.#showAccess()
    // Rewriting the value while typing would move the caret.
    if (this.#title.value !== title) this.#title.value = title
  }

  // A read-only note shows the header without offering to change it.
  #showAccess = () => {
    const editable = this.#editor.isEditable
    const name = `${labelOf(this.#node.attrs.kind)} callout`
    this.#kindButton.setAttribute('aria-label', editable ? `${name}. Change kind` : name)
    if (editable) this.#kindButton.title = 'Change kind'
    else this.#kindButton.removeAttribute('title')
    this.#kindButton.disabled = !editable
    this.#title.readOnly = !editable
  }

  #setAttrs(attrs) {
    const pos = this.#getPos()
    if (typeof pos !== 'number') return
    const { tr } = this.#editor.state
    this.#editor.view.dispatch(tr.setNodeMarkup(pos, undefined, { ...this.#node.attrs, ...attrs }))
  }

  // Enter, Escape or ↓ go on to the body's first line.
  #titleKey(event) {
    if (event.isComposing || !['Enter', 'Escape', 'ArrowDown'].includes(event.key)) return
    event.preventDefault()
    const pos = this.#getPos()
    if (typeof pos !== 'number') return
    // The first place for a caret inside, whatever the first block is.
    const inside = Selection.near(this.#editor.state.doc.resolve(pos + 1))
    this.#editor.chain().setTextSelection(inside.from).focus().run()
  }

  #toggleKinds() {
    if (this.#menu) {
      this.#closeKinds(true)
      return
    }
    const { left, top, bottom } = this.#kindButton.getBoundingClientRect()
    const current = this.#node.attrs.kind
    const items = CALLOUT_KINDS.map((kind) => ({
      id: kind,
      label: KIND_LABELS[kind],
      checked: kind === current,
    }))
    const layer = document.body.appendChild(document.createElement('div'))
    const root = createRoot(layer)
    this.#menu = { layer, root }
    // Drawn at once, so the menu has its size before it is placed and focused.
    flushSync(() =>
      root.render(
        createElement(BlockMenu, {
          label: 'Callout kind',
          groups: [{ label: 'Kind', items }],
          anchor: { left, top, bottom },
          opener: this.#kindButton,
          onRun: (kind) => {
            this.#closeKinds(true)
            this.#setAttrs({ kind })
          },
          onClose: (returnFocus) => this.#closeKinds(returnFocus),
        }),
      ),
    )
    this.#kindButton.setAttribute('aria-expanded', 'true')
  }

  #closeKinds(returnFocus) {
    if (!this.#menu) return
    const { layer, root } = this.#menu
    this.#menu = null
    // Unmounting from inside the menu's own event must wait for React to finish it.
    queueMicrotask(() => {
      root.unmount()
      layer.remove()
    })
    this.#kindButton.setAttribute('aria-expanded', 'false')
    if (returnFocus) this.#kindButton.focus()
  }
}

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
    return ['aside', { 'data-callout': node.attrs.kind, 'data-title': node.attrs.title }, 0]
  },

  addNodeView() {
    return ({ node, editor, getPos }) => new CalloutView(node, editor, getPos)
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
        tokens: blockTokens(lexer, body),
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
    // Trimmed as reading trims it, so spaces typed around a title never reach the file.
    const title = node.attrs.title.trim()
    const header = `> [!${node.attrs.kind}]${title ? ` ${title}` : ''}`
    const isEmpty = (node.content ?? []).every(
      (child) => child.type === 'paragraph' && !child.content?.length,
    )
    if (isEmpty) {
      return header
    }
    return `${header}\n${this.parent(node, h, ctx)}`
  },
})
