import katex from 'katex'
import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { EDIT_MATH, applyMathEdit, isMath } from '../extensions/math.js'
import { isComposing } from '../../ui/keys.js'
import { placePopover } from '../../ui/placePopover.js'

// KaTeX output for `latex`, or the reason it cannot be drawn. `trust` stays off, so
// commands like \href cannot add links or scripts.
function preview(latex, displayMode) {
  try {
    return { html: katex.renderToString(latex, { displayMode, throwOnError: true }) }
  } catch (error) {
    return { error: error?.message?.replace(/^KaTeX parse error: /, '') ?? 'Invalid LaTeX' }
  }
}

// Popover for editing an equation's LaTeX with a live preview (docs/03 §3), opened by the
// editor's `editMath` event. Enter saves, Shift+Enter adds a line, Esc cancels, and a
// click elsewhere saves.
export const MathEditor = memo(function MathEditor({ editor }) {
  const [editing, setEditing] = useState(null)

  useEffect(() => {
    if (!editor) return undefined
    const open = ({ pos }) => {
      const node = editor.state.doc.nodeAt(pos)
      const dom = editor.view.nodeDOM(pos)
      if (!isMath(node) || !(dom instanceof Element)) return
      const rect = dom.getBoundingClientRect()
      setEditing({
        pos,
        node,
        block: node.type.name === 'blockMath',
        anchor: { left: rect.left, top: rect.top, bottom: rect.bottom },
      })
    }
    editor.on(EDIT_MATH, open)
    return () => editor.off(EDIT_MATH, open)
  }, [editor])

  // `latex` null cancels, leaving the note untouched.
  const close = useCallback(
    (latex) => {
      setEditing(null)
      if (!editing) return
      const { pos, node } = editing
      // Only if the equation is still the one opened.
      const unchanged = editor.state.doc.nodeAt(pos) === node
      if (unchanged && latex !== null) applyMathEdit(editor, pos, latex)
      else if (unchanged) editor.chain().setNodeSelection(pos).focus().run()
      else editor.commands.focus()
    },
    [editor, editing],
  )

  if (!editing) return null
  return <MathPopover key={editing.pos} editing={editing} onClose={close} />
})

function MathPopover({ editing, onClose }) {
  const { node, block, anchor } = editing
  const [latex, setLatex] = useState(node.attrs.latex)
  const popover = useRef(null)
  const input = useRef(null)
  const shown = preview(latex, block)

  useLayoutEffect(() => placePopover(popover.current, anchor), [anchor])

  useEffect(() => {
    input.current.focus()
    input.current.select()
  }, [])

  // A click elsewhere keeps what was typed.
  useEffect(() => {
    const outside = (event) => {
      if (event.target instanceof Node && popover.current?.contains(event.target)) return
      onClose(input.current.value)
    }
    document.addEventListener('pointerdown', outside, true)
    return () => document.removeEventListener('pointerdown', outside, true)
  }, [onClose])

  const onKeyDown = (event) => {
    if (isComposing(event)) return
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault()
      onClose(latex)
    } else if (event.key === 'Escape') {
      event.preventDefault()
      // Cancelling a new, still empty equation removes it.
      onClose(node.attrs.latex ? null : '')
    }
  }

  const inputId = 'math-editor-input'
  const errorId = 'math-editor-error'
  return (
    <div
      ref={popover}
      role="dialog"
      aria-label={block ? 'Edit equation' : 'Edit inline equation'}
      className="menu-enter fixed z-50 flex w-96 max-w-[calc(100vw-1rem)] flex-col gap-2 rounded-xl border border-stone-200 bg-white p-3 shadow-lg shadow-stone-900/10 dark:border-stone-700 dark:bg-stone-900 dark:shadow-black/40"
    >
      <label htmlFor={inputId} className="text-xs font-medium text-stone-500 dark:text-stone-400">
        LaTeX
      </label>
      <textarea
        ref={input}
        id={inputId}
        value={latex}
        rows={block ? 3 : 1}
        spellCheck={false}
        aria-invalid={Boolean(latex.trim() && shown.error)}
        aria-describedby={latex.trim() && shown.error ? errorId : undefined}
        onChange={(event) => setLatex(event.target.value)}
        onKeyDown={onKeyDown}
        placeholder={block ? 'e.g. \\int_0^1 x^2 \\, dx' : 'e.g. e^{i\\pi} + 1 = 0'}
        className="w-full resize-y rounded-lg border border-stone-200 bg-stone-50 px-2.5 py-1.5 font-mono text-sm text-stone-900 outline-none focus:border-indigo-400 dark:border-stone-700 dark:bg-stone-800 dark:text-stone-100"
      />
      <div
        aria-hidden="true"
        className="min-h-8 overflow-x-auto rounded-lg px-1 py-1 text-stone-900 dark:text-stone-100"
      >
        {latex.trim() && shown.html && <div dangerouslySetInnerHTML={{ __html: shown.html }} />}
      </div>
      {latex.trim() && shown.error && (
        <p id={errorId} className="text-sm text-red-700 dark:text-red-300">
          <span aria-hidden="true">⚠ </span>
          {shown.error}
        </p>
      )}
      <p className="text-xs text-stone-500 dark:text-stone-400">
        Enter to save · Shift+Enter for a new line · Esc to cancel
      </p>
    </div>
  )
}
