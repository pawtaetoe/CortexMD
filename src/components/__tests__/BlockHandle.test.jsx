// @vitest-environment jsdom
import { EditorContent, useEditor } from '@tiptap/react'
import { StrictMode, act, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { BlockSelection } from '../../editor/blockSelection.js'
import { BlockKeys } from '../../editor/extensions/blockKeys.js'
import {
  HeadingFolds,
  foldedSelection,
  isFolded,
  toggleFold,
} from '../../editor/extensions/headingFolds.js'
import { createExtensions } from '../../editor/extensions/index.js'
import { MarkdownCodec } from '../../editor/markdownCodec.js'
import { BlockHandle } from '../BlockHandle.jsx'

const listNotes = vi.fn()
vi.mock('../../vault.js', () => ({
  listNotes: () => listNotes(),
  searchNotes: async () => [],
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// jsdom has no layout: every text range sits at the top left, one line high.
const LINE = { left: 0, top: 0, right: 0, bottom: 16, width: 0, height: 16, x: 0, y: 0 }
Range.prototype.getClientRects = () => [LINE]
Range.prototype.getBoundingClientRect = () => LINE
Element.prototype.scrollIntoView = () => {}

const codec = new MarkdownCodec()
let root, container, editor

function Harness({ markdown, transfer, onError }) {
  const instance = useEditor({
    extensions: [...createExtensions(), BlockKeys, HeadingFolds],
    content: codec.parse(markdown),
  })
  useEffect(() => {
    editor = instance
  }, [instance])
  return (
    <BlockHandle
      editor={instance}
      codec={codec}
      transfer={transfer}
      notePath="here.md"
      onError={onError}
    >
      <EditorContent editor={instance} />
    </BlockHandle>
  )
}

async function mount(markdown, { transfer, onError } = {}) {
  await act(async () =>
    root.render(
      <StrictMode>
        <Harness markdown={markdown} transfer={transfer} onError={onError} />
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
const handle = () => container.querySelector('[data-block-handle] button')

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

  it('collapses and expands a heading’s section', async () => {
    await mount('## Plan\n\nStep\n')
    openMenuAt('Plan')
    act(() => item('Collapse section').click())
    expect(isFolded(editor.state, 0)).toBe(true)
    expect(markdown()).toBe('## Plan\n\nStep\n')
    openMenuAt('Plan')
    expect(item('Collapse section')).toBeUndefined()
    act(() => item('Expand section').click())
    expect(isFolded(editor.state, 0)).toBe(false)
  })

  it('selects a folded heading alone after a drag that drops nowhere', async () => {
    await mount('## Plan\n\nStep\n\nMore\n')
    act(() => toggleFold(editor.view, 0))
    act(() => editor.view.dispatch(editor.state.tr.setSelection(foldedSelection(editor.state, 0))))
    act(() => handle().dispatchEvent(new Event('dragend', { bubbles: true })))
    const { selection } = editor.state
    expect(selection.blocks().map(({ node }) => node.textContent)).toEqual(['Plan'])
    expect(isFolded(editor.state, 0)).toBe(true)
  })

  it('offers no section item for text or H4', async () => {
    await mount('Alpha\n\n#### Deep\n')
    openMenuAt('Alpha')
    expect(item('Collapse section')).toBeUndefined()
    press(document.activeElement, 'Escape')
    openMenuAt('Deep')
    expect(item('Collapse section')).toBeUndefined()
  })

  it('turns a list item into another list type', async () => {
    await mount('- one\n- two\n')
    openMenuAt('two')
    expect(item('Bulleted list').getAttribute('aria-checked')).toBe('true')
    act(() => item('Numbered list').click())
    expect(markdown()).toBe('- one\n\n1. two\n')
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

describe('the menu on selected blocks', () => {
  // Selects the blocks from `anchor` to `head`, then Ctrl+/.
  function openMenuOn(anchor, head) {
    act(() => editor.commands.focus())
    act(() =>
      editor.view.dispatch(
        editor.state.tr.setSelection(BlockSelection.create(editor.state.doc, anchor, head)),
      ),
    )
    press(editor.view.dom, '/', { ctrlKey: true })
  }

  const selectedTexts = () => {
    expect(editor.state.selection).toBeInstanceOf(BlockSelection)
    return editor.state.selection.blocks().map(({ node }) => node.textContent)
  }

  // "## A" is 3 positions long, as is each one-letter paragraph.
  it('turns every block, keeping them selected, with no section item', async () => {
    await mount('## A\n\nB\n\nC\n')
    openMenuOn(0, 6)
    expect(menu().getAttribute('aria-label')).toBe('Options for the selected blocks')
    expect(item('Collapse section')).toBeUndefined()
    expect(item('Heading 2').getAttribute('aria-checked')).toBe('false')
    act(() => item('Heading 2').click())
    expect(markdown()).toBe('## A\n\n## B\n\n## C\n')
    expect(selectedTexts()).toEqual(['A', 'B', 'C'])
  })

  it('duplicates them all, selecting the copies', async () => {
    await mount('A\n\nB\n\nC\n')
    openMenuOn(0, 3)
    act(() => item('Duplicate').click())
    expect(markdown()).toBe('A\n\nB\n\nA\n\nB\n\nC\n')
    expect(selectedTexts()).toEqual(['A', 'B'])
    expect(editor.state.selection.from).toBe(6)
  })

  it('moves them together, disabling the way they cannot go', async () => {
    await mount('A\n\nB\n\nC\n')
    openMenuOn(0, 3)
    expect(item('Move up').getAttribute('aria-disabled')).toBe('true')
    act(() => item('Move down').click())
    expect(markdown()).toBe('C\n\nA\n\nB\n')
    expect(selectedTexts()).toEqual(['A', 'B'])
  })

  it('deletes them all', async () => {
    await mount('A\n\nB\n\nC\n')
    openMenuOn(3, 0)
    act(() => item('Delete').click())
    expect(markdown()).toBe('C\n')
  })

  it('copies every selected list item as one list', async () => {
    const writeText = vi.fn(async () => {})
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    await mount('1. a\n2. b\n3. c\n')
    // Inside the list, each item is 5 positions long.
    openMenuOn(6, 11)
    await act(async () => item('Copy as Markdown').click())
    expect(writeText).toHaveBeenCalledWith('2. b\n3. c\n')
  })
})

describe('dragging a block', () => {
  // A drag event as the browser fires it, carrying `transfer`.
  const dragEvent = (type, transfer) => {
    const event = new Event(type, { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'dataTransfer', { value: transfer })
    return event
  }
  const transfer = () => {
    const data = {}
    return {
      data,
      clearData: () => {},
      setData: (type, value) => (data[type] = value),
      setDragImage: () => {},
      effectAllowed: 'none',
    }
  }

  // The pointer over the block holding `text`; jsdom has no layout, so the view says where.
  async function hover(text) {
    let pos = null
    editor.state.doc.descendants((node, at) => {
      if (pos === null && node.isText && node.text.includes(text)) pos = at
    })
    editor.view.posAtCoords = () => ({ pos, inside: -1 })
    act(() =>
      editor.view.dom.dispatchEvent(
        new MouseEvent('mousemove', { bubbles: true, clientX: 10, clientY: 10 }),
      ),
    )
    await nextFrame()
  }

  it('starts on the first move after pressing the handle, with no hover wait', async () => {
    await mount('Alpha\n\nBeta\n')
    await hover('Beta')
    // Ready one frame after the pointer reached the block.
    const lifts = handle().closest('[draggable="true"]')
    expect(lifts.className).not.toMatch(/pointer-events-none/)
    // WebKit does not reliably drag a draggable button, so a plain box lifts.
    expect(lifts.tagName).toBe('DIV')
    expect(handle().getAttribute('draggable')).toBeNull()
    // A press on it never starts a text selection.
    expect(lifts.classList).toContain('select-none')
    act(() => handle().dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })))
    // What the browser fires on the first move past its drag threshold.
    const data = transfer()
    const start = dragEvent('dragstart', data)
    act(() => handle().dispatchEvent(start))
    expect(start.defaultPrevented).toBe(false)
    expect(editor.view.dragging.node.from).toBe(7)
    expect(data.data['text/plain']).toBe('Beta')
  })
})

describe('Turn into page and Move to…', () => {
  const status = () => container.querySelector('[role="status"]').textContent
  const picker = () => document.querySelector('[role="dialog"][aria-label="Move to"]')
  const pickerInput = () => picker().querySelector('input')
  const noteOptions = () => [...picker().querySelectorAll('[role="option"]')]

  beforeEach(() => {
    listNotes.mockReset().mockResolvedValue([
      { path: 'here.md', title: 'Here' },
      { path: 'other.md', title: 'Other' },
    ])
  })

  it('turns the block into a page and says so', async () => {
    const transfer = vi.fn(async (range, to) => to)
    await mount('Alpha\n\nBeta\n', { transfer })
    openMenuAt('Beta')
    await act(async () => item('Turn into page').click())
    // "Alpha" is 7 positions long, "Beta" 6.
    expect(transfer).toHaveBeenCalledWith({ from: 7, to: 13 }, { kind: 'newPage' })
    expect(status()).toBe('Turned into a page')
  })

  it('takes every selected block along', async () => {
    const transfer = vi.fn(async (range, to) => to)
    await mount('A\n\nB\n\nC\n', { transfer })
    act(() => editor.commands.focus())
    act(() =>
      editor.view.dispatch(
        editor.state.tr.setSelection(BlockSelection.create(editor.state.doc, 0, 3)),
      ),
    )
    press(editor.view.dom, '/', { ctrlKey: true })
    await act(async () => item('Turn into page').click())
    expect(transfer).toHaveBeenCalledWith({ from: 0, to: 6 }, { kind: 'newPage' })
  })

  it('takes only the block itself when it sits inside a selected block', async () => {
    const transfer = vi.fn(async (range, to) => to)
    await mount('> [!TIP]\n> inside\n\nAfter\n', { transfer })
    act(() => editor.commands.focus())
    act(() =>
      editor.view.dispatch(
        editor.state.tr.setSelection(BlockSelection.create(editor.state.doc, 0)),
      ),
    )
    // The handle of the callout's own paragraph, at position 1.
    act(() => editor.emit('openBlockMenu', { node: editor.state.doc.nodeAt(1), pos: 1 }))
    await act(async () => item('Turn into page').click())
    const inner = editor.state.doc.nodeAt(1).nodeSize
    expect(transfer).toHaveBeenCalledWith({ from: 1, to: 1 + inner }, { kind: 'newPage' })
  })

  it('offers neither while the note cannot take the write, nor for an empty block', async () => {
    await mount('Alpha\n')
    openMenuAt('Alpha')
    expect(item('Turn into page').getAttribute('aria-disabled')).toBe('true')
    expect(item('Move to…').getAttribute('aria-disabled')).toBe('true')
    press(document.activeElement, 'Escape')

    act(() => root.unmount())
    root = createRoot(container)
    await mount('Alpha\n', { transfer: vi.fn() })
    act(() => editor.commands.insertContentAt(editor.state.doc.content.size, { type: 'paragraph' }))
    act(() => editor.commands.setTextSelection(editor.state.doc.content.size - 1))
    act(() => editor.commands.focus())
    press(editor.view.dom, '/', { ctrlKey: true })
    expect(item('Turn into page').getAttribute('aria-disabled')).toBe('true')
    expect(item('Move to…').getAttribute('aria-disabled')).toBe('true')
  })

  it('moves the block to the note picked, never offering this one', async () => {
    const transfer = vi.fn(async (range, to) => to)
    await mount('Alpha\n\nBeta\n', { transfer })
    openMenuAt('Beta')
    await act(async () => item('Move to…').click())
    expect(menu()).toBeNull()
    await nextFrame()
    expect(document.activeElement).toBe(pickerInput())
    expect(noteOptions().map((option) => option.textContent)).toEqual(['Otherother'])
    await act(async () => press(pickerInput(), 'Enter'))
    expect(picker()).toBeNull()
    expect(transfer).toHaveBeenCalledWith({ from: 7, to: 13 }, { kind: 'note', path: 'other.md' })
    expect(status()).toBe('Moved to Other')
    await nextFrame()
    expect(editor.view.hasFocus()).toBe(true)
  })

  it('closes the picker on Esc without moving anything', async () => {
    const transfer = vi.fn()
    await mount('Alpha\n', { transfer })
    openMenuAt('Alpha')
    await act(async () => item('Move to…').click())
    press(pickerInput(), 'Escape')
    expect(picker()).toBeNull()
    expect(transfer).not.toHaveBeenCalled()
    await nextFrame()
    expect(editor.view.hasFocus()).toBe(true)
  })

  it('shows a move that failed', async () => {
    const failure = { code: 'STALE_REV', message: 'Changed.' }
    const onError = vi.fn()
    await mount('Alpha\n', { transfer: vi.fn(async () => Promise.reject(failure)), onError })
    openMenuAt('Alpha')
    await act(async () => item('Turn into page').click())
    expect(onError).toHaveBeenCalledWith(failure)
    expect(status()).toBe('')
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
