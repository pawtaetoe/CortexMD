// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'

const render = vi.fn()
vi.mock('mermaid', () => ({ default: { initialize: vi.fn(), render } }))

const codec = new MarkdownCodec()
let editor

beforeEach(() => {
  render.mockReset()
  render.mockImplementation(async (_id, source) => ({ svg: `<svg data-source="${source}"></svg>` }))
})

afterEach(() => editor?.destroy())

function open(markdown) {
  editor = new Editor({
    element: document.createElement('div'),
    extensions: createExtensions(),
    content: codec.parse(markdown),
  })
}

const block = () => editor.view.dom.querySelector('.mermaid-block')
const drawnSource = () => block().querySelector('svg')?.dataset.source

describe('code blocks', () => {
  it('colour code by language', () => {
    open('```js\nconst a = 1\n```\n')
    expect(editor.view.dom.querySelector('pre .hljs-keyword')?.textContent).toBe('const')
    expect(block()).toBeNull()
  })
})

describe('Mermaid blocks', () => {
  it('draw the diagram and hide the source until the caret is inside', async () => {
    open('Intro\n\n```mermaid\ngraph TD\n```\n')
    await vi.waitFor(() => expect(drawnSource()).toBe('graph TD'))
    expect(block().classList).not.toContain('is-editing')
    editor.commands.setTextSelection(editor.state.doc.firstChild.nodeSize + 2)
    expect(block().classList).toContain('is-editing')
    editor.commands.setTextSelection(1)
    expect(block().classList).not.toContain('is-editing')
  })

  it('redraw after a pause in typing', async () => {
    open('```mermaid\ngraph TD\n```\n')
    await vi.waitFor(() => expect(drawnSource()).toBe('graph TD'))
    editor.commands.insertContentAt(editor.state.doc.firstChild.nodeSize - 1, '\n  A --> B')
    expect(render).toHaveBeenCalledTimes(1)
    await vi.waitFor(() => expect(drawnSource()).toBe('graph TD\n  A --> B'))
  })

  it('explain a diagram that cannot be drawn, and keep its source visible', async () => {
    render.mockRejectedValue(new Error('Parse error on line 1'))
    open('```mermaid\nnot a diagram\n```\n')
    await vi.waitFor(() => expect(block().classList).toContain('has-error'))
    expect(block().textContent).toContain('Couldn’t draw this diagram. Parse error on line 1')
  })

  it('save as a fenced block', () => {
    open('```mermaid\ngraph TD\n```\n')
    expect(codec.serialize(editor.getJSON())).toBe('```mermaid\ngraph TD\n```\n')
  })
})
