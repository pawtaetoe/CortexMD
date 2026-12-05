import { NodeSelection, TextSelection } from '@tiptap/pm/state'
import { EDIT_MATH } from './extensions/math.js'

// Inline styles on the formatting toolbar (docs/03 §3), with their Tiptap shortcuts.
export const FORMATS = [
  { mark: 'bold', label: 'Bold', glyph: 'B', keys: 'B', run: (chain) => chain.toggleBold() },
  { mark: 'italic', label: 'Italic', glyph: 'I', keys: 'I', run: (chain) => chain.toggleItalic() },
  {
    mark: 'strike',
    label: 'Strikethrough',
    glyph: 'S',
    keys: 'Shift+S',
    run: (chain) => chain.toggleStrike(),
  },
  {
    mark: 'code',
    label: 'Inline code',
    glyph: '<>',
    keys: 'E',
    run: (chain) => chain.toggleCode(),
  },
]

// Whether the toolbar applies: text selected inside one non-code text block.
export function canFormat(state) {
  const { selection } = state
  if (selection.empty || selection instanceof NodeSelection) return false
  const { $from, $to } = selection
  return $from.sameParent($to) && $from.parent.isTextblock && !$from.parent.type.spec.code
}

// A typed address as a link target: bare domains get `https://`; blank means none.
export function normalizeHref(input) {
  const href = input.trim()
  if (!href) return ''
  if (/^[a-z][a-z0-9+.-]*:/i.test(href) || href.startsWith('#') || href.startsWith('/')) return href
  return `https://${href}`
}

// Links the selection (or the whole link the caret is in) to `input`; blank unlinks.
// False when the address is refused, e.g. a `javascript:` URL.
export function setLink(editor, input) {
  const href = normalizeHref(input)
  const chain = editor.chain().focus().extendMarkRange('link')
  if (!href) return chain.unsetLink().run()
  return chain.setLink({ href }).run()
}

// Turns the selected text into inline math and opens it for editing.
export function selectionToMath(editor) {
  const { state } = editor
  if (!canFormat(state)) return false
  const { from, to } = state.selection
  const latex = state.doc.textBetween(from, to)
  const math = state.schema.nodes.inlineMath.create({ latex })
  editor.once('transaction', () => editor.emit(EDIT_MATH, { pos: from }))
  return editor
    .chain()
    .command(({ tr }) => {
      tr.replaceWith(from, to, math)
      tr.setSelection(TextSelection.create(tr.doc, from + math.nodeSize))
      return true
    })
    .run()
}
