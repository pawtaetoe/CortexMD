// @vitest-environment jsdom
import { EditorContent, useEditor } from '@tiptap/react'
import { StrictMode, act, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { BlockKeys } from '../../editor/extensions/blockKeys.js'
import { createExtensions } from '../../editor/extensions/index.js'
import { MarkdownCodec } from '../../editor/markdownCodec.js'
import { BlockHandle } from '../BlockHandle.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// jsdom has no layout: every text range sits at the top left, one line high.
const LINE = { left: 0, top: 0, right: 0, bottom: 16, width: 0, height: 16, x: 0, y: 0 }
Range.prototype.getClientRects = () => [LINE]
Range.prototype.getBoundingClientRect = () => LINE
Element.prototype.scrollIntoView = () => {}

const codec = new MarkdownCodec()
let root, container, editor

function Harness({ markdown }) {
  const instance = useEditor({
    extensions: [...createExtensions(), BlockKeys],
    content: codec.parse(markdown),
  })
  useEffect(() => {
    editor = instance
  }, [instance])
  return (
    <BlockHandle editor={instance} codec={codec}>
      <EditorContent editor={instance} />
    </BlockHandle>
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
// Tiptap moves focus on the next frame.
const nextFrame = () => act(() => new Promise((resolve) => requestAnimationFrame(resolve)))
const menu = () => document.querySelector('[role="menu"]')
const items = () => [...document.querySelectorAll('[role="menu"] [data-item]')]
const item = (label) => items().find((element) => element.textContent.includes(label))
const handle = () => container.querySelector('[data-block-handle]')

function press(target, key, init = {}) {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }),
    )
  })
}

// Caret in the block holding `text`, then Ctrl+/.
function openMenuAt(text) {
  let pos = null
  editor.state.doc.descendants((node, at) => {
    if (pos === null && node.isText && node.text.includes(text)) pos = at + node.text.indexOf(text)
  })
  act(() => editor.commands.setTextSelection(pos))
  act(() => editor.commands.focus())
  press(editor.view.dom, '/', { ctrlKey: true })
}

describe('BlockHandle', () => {
  it('opens the menu with Ctrl+/ on the caret’s block, its type checked', async () => {
    await mount('Alpha\n\nBeta\n')
    openMenuAt('Beta')
    expect(menu()).not.toBeNull()
    expect(document.activeElement).toBe(items()[0])
    expect(item('Text').getAttribute('aria-checked')).toBe('true')
    expect(item('Heading 1').getAttribute('aria-checked')).toBe('false')
    expect(handle().getAttribute('aria-expanded')).toBe('true')
  })

  it('turns the block into the picked type and returns to the text', async () => {
    await mount('Alpha\n\nBeta\n')
    openMenuAt('Beta')
    press(document.activeElement, 'ArrowDown')
    expect(document.activeElement).toBe(item('Heading 1'))
    press(document.activeElement, 'Enter')
    expect(markdown()).toBe('Alpha\n\n# Beta\n')
    expect(menu()).toBeNull()
    await nextFrame()
    expect(editor.view.hasFocus()).toBe(true)
  })

  it('closes on Esc, leaving the note as it was', async () => {
    await mount('Alpha\n')
    openMenuAt('Alpha')
    press(document.activeElement, 'Escape')
    expect(menu()).toBeNull()
    expect(markdown()).toBe('Alpha\n')
    await nextFrame()
    expect(editor.view.hasFocus()).toBe(true)
  })

  it('disables moves that have nowhere to go', async () => {
    await mount('Alpha\n\nBeta\n')
    openMenuAt('Alpha')
    expect(item('Move up').getAttribute('aria-disabled')).toBe('true')
    expect(item('Move down').getAttribute('aria-disabled')).toBeNull()
    act(() => item('Move up').click())
    expect(menu()).not.toBeNull()
    act(() => item('Move down').click())
    expect(markdown()).toBe('Beta\n\nAlpha\n')
  })

  it('duplicates and deletes from the menu', async () => {
    await mount('Alpha\n\nBeta\n')
    openMenuAt('Beta')
    act(() => item('Duplicate').click())
    expect(markdown()).toBe('Alpha\n\nBeta\n\nBeta\n')
    openMenuAt('Alpha')
    act(() => item('Delete').click())
    expect(markdown()).toBe('Beta\n\nBeta\n')
  })

  it('offers no Turn into for a list item', async () => {
    await mount('- one\n- two\n')
    openMenuAt('two')
    expect(document.querySelector('[role="group"][aria-label="Turn into"]')).toBeNull()
    expect(items()[0].textContent).toContain('Duplicate')
  })

  it('copies the block as Markdown and says so', async () => {
    const writeText = vi.fn(async () => {})
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    await mount('Intro\n\n## Plan **now**\n')
    openMenuAt('Plan')
    await act(async () => item('Copy as Markdown').click())
    expect(writeText).toHaveBeenCalledWith('## Plan **now**\n')
    const status = container.querySelector('[role="status"]')
    expect(status.textContent).toBe('Copied as Markdown')
    // A second copy shows a fresh notice, so it is announced again.
    const first = status.firstChild
    openMenuAt('Intro')
    await act(async () => item('Copy as Markdown').click())
    expect(writeText).toHaveBeenLastCalledWith('Intro\n')
    expect(status.firstChild).not.toBe(first)
  })

  it('says when copying fails', async () => {
    const writeText = vi.fn(async () => {
      throw new Error('denied')
    })
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    await mount('Alpha\n')
    openMenuAt('Alpha')
    await act(async () => item('Copy as Markdown').click())
    expect(container.querySelector('[role="status"]').textContent).toMatch(/Couldn’t copy/)
  })

  it('does nothing when the block changed while the menu was open', async () => {
    await mount('Alpha\n\nBeta\n')
    openMenuAt('Beta')
    act(() => editor.commands.insertContentAt(1, 'X'))
    act(() => item('Delete').click())
    expect(markdown()).toBe('XAlpha\n\nBeta\n')
    expect(menu()).toBeNull()
  })

  it('closes on a click elsewhere without taking focus back', async () => {
    await mount('Alpha\n')
    openMenuAt('Alpha')
    const outside = document.body.appendChild(document.createElement('button'))
    act(() => outside.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })))
    expect(menu()).toBeNull()
    expect(editor.view.hasFocus()).toBe(false)
    outside.remove()
  })

  it('toggles the menu from its handle', async () => {
    await mount('Alpha\n')
    openMenuAt('Alpha')
    act(() => handle().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })))
    expect(menu()).not.toBeNull()
    act(() => handle().click())
    expect(menu()).toBeNull()
  })
})

describe('block shortcuts', () => {
  it('moves blocks with Ctrl+Shift+arrows and duplicates with Ctrl+D', async () => {
    await mount('Alpha\n\nBeta\n')
    openMenuAt('Alpha')
    press(document.activeElement, 'Escape')
    press(editor.view.dom, 'ArrowDown', { ctrlKey: true, shiftKey: true })
    expect(markdown()).toBe('Beta\n\nAlpha\n')
    press(editor.view.dom, 'd', { ctrlKey: true })
    expect(markdown()).toBe('Beta\n\nAlpha\n\nAlpha\n')
  })
})
