// @vitest-environment jsdom
import { EditorContent, useEditor } from '@tiptap/react'
import { StrictMode, act, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { createExtensions } from '../../editor/extensions/index.js'
import { EDIT_MATH, MathEditing } from '../../editor/extensions/math.js'
import { MarkdownCodec } from '../../editor/markdownCodec.js'
import { MathEditor } from '../MathEditor.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true
Element.prototype.scrollIntoView = () => {}

const codec = new MarkdownCodec()
let root, container, editor

function Harness({ markdown }) {
  const instance = useEditor({
    extensions: [...createExtensions(), MathEditing],
    content: codec.parse(markdown),
  })
  useEffect(() => {
    editor = instance
  }, [instance])
  return (
    <>
      <EditorContent editor={instance} />
      <MathEditor editor={instance} />
    </>
  )
}

async function mount(markdown) {
  await act(async () =>
    root.render(
      <StrictMode>
        <Harness markdown={markdown} />
      </StrictMode>,
    ),
  )
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  editor = null
})

const markdown = () => codec.serialize(editor.getJSON())
const dialog = () => document.querySelector('[role="dialog"]')
const input = () => dialog().querySelector('textarea')

function edit(pos) {
  act(() => editor.emit(EDIT_MATH, { pos }))
}

function typeInto(value) {
  const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set
  act(() => {
    setter.call(input(), value)
    input().dispatchEvent(new Event('input', { bubbles: true }))
  })
}

function press(key, init = {}) {
  act(() => {
    input().dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, ...init }))
  })
}

describe('MathEditor', () => {
  it('opens with the equation’s LaTeX and its preview', async () => {
    await mount('$$\nx^2\n$$\n')
    edit(0)
    expect(dialog().getAttribute('aria-label')).toBe('Edit equation')
    expect(input().value).toBe('x^2')
    expect(document.activeElement).toBe(input())
    expect(dialog().querySelector('.katex')).not.toBeNull()
  })

  it('saves on Enter', async () => {
    await mount('$$\nx^2\n$$\n')
    edit(0)
    typeInto('y^3')
    press('Enter')
    expect(dialog()).toBeNull()
    expect(markdown()).toBe('$$\ny^3\n$$\n')
  })

  it('keeps the note as it was on Esc', async () => {
    await mount('$$\nx^2\n$$\n')
    edit(0)
    typeInto('y^3')
    press('Escape')
    expect(dialog()).toBeNull()
    expect(markdown()).toBe('$$\nx^2\n$$\n')
  })

  it('removes a new equation cancelled while empty', async () => {
    await mount('Intro\n')
    act(() => {
      editor.commands.setTextSelection(3)
      editor.commands.setMathBlock()
    })
    expect(dialog()).not.toBeNull()
    press('Escape')
    expect(markdown()).toBe('Intro\n')
  })

  it('saves what was typed on a click elsewhere', async () => {
    await mount('Euler $e$ here\n')
    edit(7)
    expect(dialog().getAttribute('aria-label')).toBe('Edit inline equation')
    typeInto('e^{i\\pi}')
    act(() => {
      document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    })
    expect(dialog()).toBeNull()
    expect(markdown()).toBe('Euler $e^{i\\pi}$ here\n')
  })

  it('explains LaTeX that cannot be drawn', async () => {
    await mount('$$\nx^2\n$$\n')
    edit(0)
    typeInto('\\frac{1}{')
    expect(input().getAttribute('aria-invalid')).toBe('true')
    expect(dialog().textContent).toMatch(/⚠/)
  })
})
