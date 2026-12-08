import { Extension, InputRule } from '@tiptap/core'
import { BlockMath, InlineMath } from '@tiptap/extension-mathematics'
import { NodeSelection, Plugin, PluginKey, Selection } from '@tiptap/pm/state'
// Adds `\ce` and `\pu` chemistry to the shared KaTeX instance.
import 'katex/contrib/mhchem'

// Pandoc rule: `$` hugs non-space content; closing `$` not followed by a digit.
export const INLINE_MATH_PATTERN = /^\$([^\s$](?:[^$\n]*[^\s$])?)\$(?![0-9$])/

// Editor event asking to edit the math node at `{ pos }`.
export const EDIT_MATH = 'editMath'

const MATH_TYPES = new Set(['inlineMath', 'blockMath'])
export const isMath = (node) => Boolean(node && MATH_TYPES.has(node.type.name))

// Inline math that never swallows prose like "$5 and $10".
export const StrictInlineMath = InlineMath.extend({
  markdownTokenizer: {
    name: 'inlineMath',
    level: 'inline',
    start: (src) => src.indexOf('$'),
    tokenize: (src) => {
      const match = INLINE_MATH_PATTERN.exec(src)
      if (!match) {
        return undefined
      }
      return { type: 'inlineMath', raw: match[0], latex: match[1] }
    },
  },
})

// Block math drawn in display style:
// - Upstream starts block math at any `$$`, splitting paragraphs mid-line.
export const LineStartBlockMath = BlockMath.configure({
  katexOptions: { displayMode: true },
}).extend({
  markdownTokenizer: {
    ...BlockMath.config.markdownTokenizer,
    start: (src) => src.match(/^\$\$/m)?.index ?? -1,
  },

  addCommands() {
    return {
      ...this.parent(),
      // An empty equation in place of the caret's empty text block, or after it, opened
      // for editing.
      setMathBlock:
        () =>
        ({ state, tr, dispatch }) => {
          const { $from } = state.selection
          if (!$from.parent.isTextblock) return false
          const empty = $from.parent.content.size === 0
          const index = $from.index($from.depth - 1)
          const container = $from.node($from.depth - 1)
          const fits = empty
            ? container.canReplaceWith(index, index + 1, this.type)
            : container.canReplaceWith(index + 1, index + 1, this.type)
          if (!fits) return false
          if (dispatch) {
            const pos = empty ? $from.before() : $from.after()
            const math = this.type.create({ latex: '' })
            if (empty) tr.replaceWith(pos, $from.after(), math)
            else tr.insert(pos, math)
            tr.setSelection(NodeSelection.create(tr.doc, pos))
            // Once applied, so listeners find the equation in the note.
            this.editor.once('transaction', () => this.editor.emit(EDIT_MATH, { pos }))
          }
          return true
        },
    }
  },

  // `$$ ` alone in a paragraph starts an equation.
  addInputRules() {
    return [
      new InputRule({
        find: /^\$\$\s$/,
        handler: ({ state, range, chain }) => {
          const $from = state.doc.resolve(range.from)
          if ($from.parent.type.name !== 'paragraph' || range.to !== $from.end()) return null
          chain().deleteRange(range).setMathBlock().run()
        },
      }),
    ]
  },
})

// Clicking math, or Enter on selected math, asks the editor UI to edit it, unless read-only.
export const MathEditing = Extension.create({
  name: 'mathEditing',

  addKeyboardShortcuts() {
    return {
      Enter: () => {
        const { selection } = this.editor.state
        if (!this.editor.isEditable) return false
        if (!(selection instanceof NodeSelection) || !isMath(selection.node)) return false
        this.editor.emit(EDIT_MATH, { pos: selection.from })
        return true
      },
    }
  },

  addProseMirrorPlugins() {
    const { editor } = this
    return [
      new Plugin({
        key: new PluginKey('mathEditing'),
        props: {
          handleClickOn: (_view, _pos, node, nodePos, _event, direct) => {
            // ProseMirror runs this in a read-only note too.
            if (!direct || !editor.isEditable || !isMath(node)) return false
            editor.emit(EDIT_MATH, { pos: nodePos })
            return true
          },
        },
      }),
    ]
  },
})

// Saves `latex` into the math node at `pos`; empty text removes it. The caret goes after it.
export function applyMathEdit(editor, pos, latex) {
  const node = editor.state.doc.nodeAt(pos)
  if (!isMath(node)) return false
  const text = latex.trim()
  return editor
    .chain()
    .command(({ tr }) => {
      if (text) tr.setNodeMarkup(pos, null, { ...node.attrs, latex: text })
      else tr.delete(pos, pos + node.nodeSize)
      const after = text ? pos + node.nodeSize : pos
      tr.setSelection(Selection.near(tr.doc.resolve(Math.min(after, tr.doc.content.size))))
      return true
    })
    .focus()
    .run()
}
