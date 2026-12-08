// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { NodeSelection } from '@tiptap/pm/state'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { EDIT_MATH, MathEditing, applyMathEdit } from '../extensions/math.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => editor?.destroy())

function open(markdown) {
  editor = new Editor({
    element: document.createElement('div'),
    extensions: [...createExtensions(), MathEditing],
    content: codec.parse(markdown),
  })
  const edits = vi.fn()
  editor.on(EDIT_MATH, edits)
  return edits
}

const markdown = () => codec.serialize(editor.getJSON())
const endOf = (index) => {
  let pos = 0
  for (let i = 0; i <= index; i += 1) pos += editor.state.doc.child(i).nodeSize
  return pos - 1
}

// Types `text` at the caret the way a keyboard does, so input rules run.
function type(text) {
  const { view } = editor
  for (const char of text) {
    const { from, to } = view.state.selection
    const handled = view.someProp('handleTextInput', (f) => f(view, from, to, char))
    if (!handled) view.dispatch(view.state.tr.insertText(char, from, to))
  }
}

describe('chemistry', () => {
  it('draws \\ce formulas instead of an error', () => {
    open('$\\ce{H2SO4 -> 2H+ + SO4^2-}$')
    const rendered = editor.view.dom.querySelector('[data-type="inline-math"]')
    expect(rendered.querySelector('.katex')).not.toBeNull()
    expect(rendered.querySelector('.katex-error')).toBeNull()
    expect(markdown()).toBe('$\\ce{H2SO4 -> 2H+ + SO4^2-}$\n')
  })
})

describe('setMathBlock', () => {
  it('replaces an empty paragraph with an empty equation and asks to edit it', () => {
    const edits = open('Intro\n\n')
    editor.commands.insertContentAt(endOf(0) + 1, { type: 'paragraph' })
    editor.commands.setTextSelection(endOf(1))
    editor.commands.setMathBlock()
    const pos = editor.state.doc.child(0).nodeSize
    expect(editor.state.doc.child(1).type.name).toBe('blockMath')
    expect(editor.state.doc.child(0).textContent).toBe('Intro')
    expect(edits).toHaveBeenCalledWith({ pos })
    expect(editor.state.selection).toBeInstanceOf(NodeSelection)
  })

  it('goes after a paragraph that has text, keeping the text', () => {
    open('Plan\n')
    editor.commands.setTextSelection(3)
    editor.commands.setMathBlock()
    expect(editor.state.doc.child(0).textContent).toBe('Plan')
    expect(editor.state.doc.child(1).type.name).toBe('blockMath')
  })

  it('asks for nothing in a dry run', () => {
    const edits = open('Plan\n')
    expect(editor.can().setMathBlock()).toBe(true)
    expect(edits).not.toHaveBeenCalled()
  })
})

describe('typing $$ and a space', () => {
  it('turns an empty paragraph into an equation', () => {
    const edits = open('Intro\n')
    editor.commands.insertContentAt(endOf(0) + 1, { type: 'paragraph' })
    editor.commands.setTextSelection(endOf(1))
    type('$$ ')
    expect(editor.state.doc.child(1).type.name).toBe('blockMath')
    expect(edits).toHaveBeenCalledTimes(1)
  })

  it('stays text after other words', () => {
    const edits = open('Costs\n')
    editor.commands.setTextSelection(endOf(0))
    type(' $$ ')
    expect(markdown()).toBe('Costs $$ \n')
    expect(edits).not.toHaveBeenCalled()
  })
})

describe('asking to edit', () => {
  it('Enter on selected math asks to edit it', () => {
    const edits = open('$$\nx^2\n$$\n')
    editor.commands.setNodeSelection(0)
    editor.view.someProp('handleKeyDown', (f) =>
      f(editor.view, new KeyboardEvent('keydown', { key: 'Enter' })),
    )
    expect(edits).toHaveBeenCalledWith({ pos: 0 })
  })

  it('Enter in text does not', () => {
    const edits = open('Plain\n')
    editor.commands.setTextSelection(2)
    editor.view.someProp('handleKeyDown', (f) =>
      f(editor.view, new KeyboardEvent('keydown', { key: 'Enter' })),
    )
    expect(edits).not.toHaveBeenCalled()
  })

  it('a click or Enter on math in a read-only note does not', () => {
    const edits = open('$$\nx^2\n$$\n')
    editor.setEditable(false)
    const math = editor.state.doc.child(0)
    const click = new MouseEvent('click')
    editor.view.someProp('handleClickOn', (f) => f(editor.view, 1, math, 0, click, true))
    editor.commands.setNodeSelection(0)
    editor.view.someProp('handleKeyDown', (f) =>
      f(editor.view, new KeyboardEvent('keydown', { key: 'Enter' })),
    )
    expect(edits).not.toHaveBeenCalled()
  })
})

describe('applyMathEdit', () => {
  it('saves new LaTeX, trimmed', () => {
    open('Euler $e$ here\n')
    const pos = 7
    expect(editor.state.doc.nodeAt(pos).type.name).toBe('inlineMath')
    applyMathEdit(editor, pos, '  e^{i\\pi}  ')
    expect(markdown()).toBe('Euler $e^{i\\pi}$ here\n')
  })

  it('removes the equation when emptied', () => {
    open('Intro\n\n$$\nx\n$$\n')
    applyMathEdit(editor, editor.state.doc.child(0).nodeSize, '   ')
    expect(markdown()).toBe('Intro\n')
  })

  it('refuses a position without math', () => {
    open('Intro\n')
    expect(applyMathEdit(editor, 0, 'x')).toBe(false)
    expect(markdown()).toBe('Intro\n')
  })
})
