// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { TextSelection } from '@tiptap/pm/state'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { currentBlock } from '../blockCommands.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import { SLASH_ITEMS } from '../slashCommands.js'
import { turnBlockInto, turnBlocksInto } from '../turnInto.js'

const render = vi.fn()
const initialize = vi.fn()
vi.mock('mermaid', () => ({ default: { initialize, render } }))

// The OS colour scheme, switched by tests.
const darkScheme = new (class extends EventTarget {
  matches = false
  switchTo(dark) {
    this.matches = dark
    this.dispatchEvent(new Event('change'))
  }
})()
window.matchMedia = () => darkScheme

const codec = new MarkdownCodec()
let editor

beforeEach(() => {
  render.mockReset()
  initialize.mockReset()
  render.mockImplementation(async (_id, source) => ({ svg: `<svg data-source="${source}"></svg>` }))
})

afterEach(() => editor?.destroy())

function open(markdown, editable = true) {
  editor = new Editor({
    element: document.createElement('div'),
    editable,
    extensions: createExtensions(),
    content: codec.parse(markdown),
  })
}

const block = () => editor.view.dom.querySelector('.mermaid-block')
const drawnSource = () => block().querySelector('svg')?.dataset.source
const diagramLabel = () => block().querySelector('.mermaid-diagram').getAttribute('aria-label')

describe('code blocks', () => {
  it('colour code by language', () => {
    open('```js\nconst a = 1\n```\n')
    expect(editor.view.dom.querySelector('pre .hljs-keyword')?.textContent).toBe('const')
    expect(block()).toBeNull()
  })

  // Words alone take highlight.js minutes at this length.
  it.each(['', 'cpp'])('show long plain text without colours, language "%s"', (language) => {
    const words = 'if else '.repeat(12_000)
    open(`\`\`\`${language}\n${words}\n\`\`\`\n`)
    expect(editor.view.dom.querySelector('pre').textContent).toBe(words)
    expect(editor.view.dom.querySelector('.hljs-keyword')).toBeNull()
  })

  it('colour long code', () => {
    const line = 'const total = add(first, "second")\n'
    open(`\`\`\`js\n${line.repeat(2_000)}\`\`\`\n`)
    expect(editor.view.dom.querySelectorAll('.hljs-keyword')).toHaveLength(2_000)
  })
})

// Code holds only text, so links and equations stay as their Markdown.
describe('text that becomes code', () => {
  const CODE = SLASH_ITEMS.find(({ id }) => id === 'codeBlock')
  const LINE =
    'End [[Plan|the *plan*]] and $x^2$ [a **b** c](https://a.b/ "t") [https://c.d/](https://c.d/) e'
  const written = 'End [[Plan|the *plan*]] and $x^2$ [a b c](https://a.b/ "t") https://c.d/ e'
  const code = (text) => `\`\`\`\n${text}\n\`\`\`\n`
  const saved = () => codec.serialize(editor.getJSON())
  const wholePage = () => ({ from: 0, to: editor.state.doc.content.size })
  const press = (key) => {
    const event = new KeyboardEvent('keydown', { key, keyCode: key === 'Backspace' ? 8 : 46 })
    return editor.view.someProp('handleKeyDown', (handle) => handle(editor.view, event))
  }

  it.each([
    ['Backspace', 5],
    ['Delete', 3],
  ])('keeps its links when %s joins it to a code block', (key, caret) => {
    open(`${code('x')}\n${LINE}\n`)
    editor.commands.setTextSelection(caret - 1)
    press(key)
    expect(saved()).toBe(code(`x${written}`))
    expect(editor.state.selection.from).toBe(2)
    editor.commands.undo()
    expect(saved()).toBe(`${code('x')}\n${LINE}\n`)
  })

  it.each([
    ['list item', '- a\n  ```\n  x\n  ```\n- ', '- a\n  ```\n  x'],
    ['task', '- [ ] a\n  ```\n  x\n  ```\n- [ ] ', '- [ ] a\n  ```\n  x'],
  ])('keeps the links of the next %s when Delete joins it to code', (_what, before, joined) => {
    const page = `${before}${LINE}\n`
    open(page)
    editor.state.doc.descendants((node, pos) => {
      if (node.type.spec.code) editor.commands.setTextSelection(pos + node.nodeSize - 1)
    })
    press('Delete')
    expect(saved()).toBe(`${joined}${written}\n  \`\`\`\n`)
    editor.commands.undo()
    expect(saved()).toBe(page)
  })

  it('still joins plain text', () => {
    open(`${code('x')}\nEnd **b**\n`)
    editor.commands.setTextSelection(4)
    press('Backspace')
    expect(saved()).toBe(code('xEnd b'))
  })

  it('stays a link in a source block', () => {
    const rows = '> '.repeat(100)
    open(`${rows}- a\n\n[[Plan]]\n`)
    let end = 0
    editor.state.doc.descendants((node, pos) => {
      if (node.type.name === 'paragraph') end = pos
    })
    editor.commands.setTextSelection(end + 1)
    press('Backspace')
    expect(saved()).toContain('[[Plan]]')
  })

  it.each([
    ['its shortcut', () => editor.commands.toggleCodeBlock()],
    ['the block menu', () => turnBlockInto(editor, currentBlock(editor.state), CODE)],
    ['the slash menu', () => CODE.run(editor.chain()).run()],
    ['the menu of selected blocks', () => turnBlocksInto(editor, wholePage(), CODE)],
  ])('keeps its links turned into code by %s', (_how, turn) => {
    open(`${LINE}\n`)
    editor.commands.setTextSelection(3)
    turn()
    expect(saved()).toBe(code(written))
  })

  it('keeps its links after a typed fence', () => {
    open(`x[[Plan]]\n`)
    editor.commands.insertContentAt({ from: 1, to: 2 }, '```')
    editor.commands.setTextSelection(4)
    editor.view.someProp('handleTextInput', (handle) => handle(editor.view, 4, 4, ' '))
    expect(saved()).toBe(code('[[Plan]]'))
  })

  it('keeps links of a deletion that ends inside a paragraph', () => {
    open(`${code('xyz')}\nEnd [[Plan]]\n`)
    editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, 2, 8)))
    press('Backspace')
    expect(saved()).toContain('[[Plan]]')
  })
})

describe('pasted HTML', () => {
  const saved = () => codec.serialize(editor.getJSON())

  it.each(['', 'app.py', 'true'])('makes no source block, data-source "%s"', (value) => {
    open('Intro\n')
    editor.commands.setTextSelection(6)
    const html = `<p>Code</p><pre data-source="${value}"><code># note [[Plan]]\n&lt;b&gt;</code></pre>`
    editor.view.pasteHTML(html, new Event('paste'))
    expect(saved()).toBe('IntroCode\n\n```\n# note [[Plan]]\n<b>\n```\n')
  })
})

// Text in more containers than are laid out, saved as it was read.
describe('source blocks', () => {
  const source = '> - [[Plan|the plan]]\n> - more'
  const deep = (levels, text) => text.replace(/^/gm, '> '.repeat(levels))
  const page = `Intro\n\n${deep(100, source)}\n\nEnd\n`
  const saved = () => codec.serialize(editor.getJSON())

  // The source block's position, node and place in the page.
  function sourceBlock() {
    let found = null
    editor.state.doc.descendants((node, pos) => {
      if (node.attrs.source) found ??= { node, pos, depth: editor.state.doc.resolve(pos).depth }
    })
    return found
  }

  beforeEach(() => open(page))

  it('save as they were read, also after typing', () => {
    expect(saved()).toBe(page)
    const { node, pos } = sourceBlock()
    expect(node.textContent).toBe(source)
    editor.commands.insertContentAt(pos + node.nodeSize - 1, ' [[New]]')
    expect(saved()).toBe(page.replace('more', 'more [[New]]'))
  })

  it('are not mistaken for code of the same text', () => {
    const code = `\`\`\`\n${source}\n\`\`\`\n`
    editor.destroy()
    open(code)
    expect(sourceBlock()).toBeNull()
    expect(saved()).toBe(code)
  })

  it.each([
    ['moved', (tr, { node, pos }) => tr.delete(pos, pos + node.nodeSize).insert(0, node)],
    ['copied', (tr, { node }) => tr.insert(0, node)],
  ])('keep their Markdown %s to the top of the page', (_how, change) => {
    editor.view.dispatch(change(editor.state.tr, sourceBlock()))
    expect(saved().startsWith(`${source}\n\nIntro\n`)).toBe(true)
  })

  it('keep their Markdown through the clipboard', () => {
    const { pos } = sourceBlock()
    editor.commands.setNodeSelection(pos)
    const { dom } = editor.view.serializeForClipboard(editor.state.selection.content())
    editor.commands.setTextSelection(1 + 'Intro'.length)
    editor.view.pasteHTML(dom.innerHTML, new Event('paste'))
    expect(saved()).toContain(`Intro\n\n${source}\n`)
    expect(saved()).toContain(deep(100, source))
  })

  it.each([
    ['text', (chain) => chain.setParagraph()],
    ['a heading', (chain) => chain.toggleHeading({ level: 2 })],
    ['a list', (chain) => chain.toggleBulletList()],
    ['a toggle', (chain) => chain.setToggle()],
    ['cleared blocks', (chain) => chain.clearNodes()],
  ])('do not turn into %s, which would save their links as plain text', (_to, change) => {
    const { pos } = sourceBlock()
    change(editor.chain().setTextSelection(pos + 1)).run()
    expect(saved()).toBe(page)
  })

  it('give their text to no paragraph that a deletion joins them to', () => {
    const { pos } = sourceBlock()
    editor.view.dispatch(editor.state.tr.delete(3, pos + 5))
    expect(saved()).toBe(page)
  })

  it('make no comment block at the end of the page', () => {
    const review = '<!-- cortex-review:start -->\n### [c1] x\n<!-- cortex-review:end -->'
    editor.destroy()
    open(`Intro\n\n${deep(100, `> a\n\n${review}`.replace(/^$/gm, '>'))}\n`)
    const { node, pos } = sourceBlock()
    const { tr } = editor.state
    editor.view.dispatch(tr.delete(pos, pos + node.nodeSize).insert(tr.doc.content.size, node))
    expect(saved()).toContain('\n <!-- cortex-review:start -->\n### [c1] x\n')
    expect(saved()).not.toContain('\n<!-- cortex-review:start -->')
  })

  it('go away when deleted whole', () => {
    const { node, pos } = sourceBlock()
    editor.view.dispatch(editor.state.tr.delete(pos, pos + node.nodeSize))
    expect(saved()).not.toContain('Plan')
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

  it('offer to edit the source only in an editable note', async () => {
    open('```mermaid\ngraph TD\n```\n', false)
    await vi.waitFor(() => expect(drawnSource()).toBe('graph TD'))
    expect(diagramLabel()).toBe('Diagram')
    editor.setEditable(true)
    expect(diagramLabel()).toBe('Diagram. Double-click to edit its source.')
    editor.setEditable(false)
    expect(diagramLabel()).toBe('Diagram')
  })

  it('keep Mermaid from leaving its own error drawing on the page', async () => {
    open('```mermaid\ngraph TD\n```\n')
    await vi.waitFor(() => expect(drawnSource()).toBe('graph TD'))
    // Every later set-up keeps it too.
    darkScheme.switchTo(true)
    await vi.waitFor(() => expect(initialize).toHaveBeenCalled())
    expect(initialize).toHaveBeenLastCalledWith(
      expect.objectContaining({ suppressErrorRendering: true }),
    )
    darkScheme.switchTo(false)
  })

  it('redraw in the new theme when the OS switches between light and dark', async () => {
    open('```mermaid\ngraph TD\n```\n')
    await vi.waitFor(() => expect(drawnSource()).toBe('graph TD'))
    render.mockImplementation(async () => ({ svg: '<svg data-source="dark"></svg>' }))
    darkScheme.switchTo(true)
    await vi.waitFor(() => expect(drawnSource()).toBe('dark'))
    expect(initialize).toHaveBeenLastCalledWith(expect.objectContaining({ theme: 'dark' }))
    darkScheme.switchTo(false)
    await vi.waitFor(() => expect(render).toHaveBeenCalledTimes(3))
    expect(initialize).toHaveBeenLastCalledWith(expect.objectContaining({ theme: 'neutral' }))
  })

  it('stop redrawing once closed', async () => {
    open('```mermaid\ngraph TD\n```\n')
    await vi.waitFor(() => expect(drawnSource()).toBe('graph TD'))
    editor.destroy()
    darkScheme.switchTo(true)
    await vi.waitFor(() => expect(initialize).toHaveBeenCalled())
    expect(render).toHaveBeenCalledTimes(1)
    darkScheme.switchTo(false)
  })
})
