// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { TextSelection } from '@tiptap/pm/state'
import { afterEach, describe, expect, it } from 'vitest'
import { blockAt, blockRange, moveBlocks } from '../blockCommands.js'
import { BlockMotion } from '../extensions/blockMotion.js'
import { HeadingFolds } from '../extensions/headingFolds.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import { fakeLayout } from './fakeLayout.js'

const codec = new MarkdownCodec()
const layout = fakeLayout()
let editor

afterEach(() => editor?.destroy())

// Opens `markdown` shown in `box`, an element on the page (a new one when left out).
function mount(
  markdown,
  { box = document.body.appendChild(document.createElement('div')), extensions = [] } = {},
) {
  editor = new Editor({
    element: box,
    extensions: [...createExtensions(), BlockMotion, ...extensions],
    content: codec.parse(markdown),
  })
}

// The block holding `text`, as `{ node, pos }`.
function block(text) {
  let found = null
  editor.state.doc.descendants((node, pos) => {
    if (found === null && node.isText && node.text.includes(text)) found = pos
  })
  return blockAt(editor.state.doc, found)
}

const paragraphs = (...texts) =>
  texts.map((text) => editor.schema.nodes.paragraph.create(null, editor.schema.text(text)))

// Drops the block holding `text` at `to`, as ProseMirror does after a drag.
function drop(text, to) {
  const { node, pos } = block(text)
  const tr = editor.state.tr.delete(pos, pos + node.nodeSize)
  editor.view.dispatch(tr.insert(tr.mapping.map(to), node).setMeta('uiEvent', 'drop'))
}

// Pastes new paragraphs of `texts` at `at`, as ProseMirror does.
function paste(at, ...texts) {
  const tr = editor.state.tr.insert(at, paragraphs(...texts))
  editor.view.dispatch(tr.scrollIntoView().setMeta('paste', true).setMeta('uiEvent', 'paste'))
}

const afterBlock = (text) => block(text).pos + block(text).node.nodeSize

// Paragraphs of more than 5 characters wrap onto a second line.
const wrapping = (element) => (element.tagName === 'P' && element.textContent.length > 5 ? 20 : 10)

describe('block motion', () => {
  it('slides a dropped block and the blocks it passed', () => {
    mount('A\n\nB\n\nC\n\nD\n')
    drop('C', 0)
    expect(layout.animated('transform')).toEqual(['A', 'B', 'C'])
    expect(layout.animated('opacity')).toEqual([])
  })

  it('with reduced motion fades in only the dropped block', () => {
    layout.reduced = true
    mount('A\n\nB\n\nC\n')
    drop('C', 0)
    expect(layout.animated('opacity')).toEqual(['C'])
    expect(layout.animated('transform')).toEqual([])
  })

  it('fades in pasted blocks and slides the blocks they push down', () => {
    mount('A\n\nB\n\nC\n')
    paste(afterBlock('A'), 'N')
    expect(layout.animated('opacity')).toEqual(['N'])
    expect(layout.animated('transform')).toEqual(['B', 'C'])
  })

  it('with reduced motion fades in only the pasted blocks', () => {
    layout.reduced = true
    mount('A\n\nB\n')
    paste(afterBlock('A'), 'N')
    expect(layout.animated()).toEqual(['N'])
  })

  it('leaves alone text pasted inside a block, though it wraps', () => {
    layout.height = wrapping
    mount('A\n\nB\n\nC\n')
    const tr = editor.state.tr.insertText('pasted long', 2)
    editor.view.dispatch(tr.setMeta('uiEvent', 'paste'))
    expect(layout.animated()).toEqual([])
  })

  it('leaves alone a copy-dropped block and the blocks it pushes, as it shows twice', () => {
    mount('A\n\nB\n\nC\n\nD\n')
    const tr = editor.state.tr.replaceRangeWith(0, 0, block('C').node)
    editor.view.dispatch(tr.setMeta('uiEvent', 'drop'))
    expect(layout.animated()).toEqual([])
  })

  it('fades in a block brought back by undo and slides the ones after it', () => {
    mount('A\n\nB\n\nC\n')
    const { node, pos } = block('B')
    editor.view.dispatch(editor.state.tr.delete(pos, pos + node.nodeSize))
    expect(layout.animated()).toEqual([])
    editor.commands.undo()
    expect(layout.animated('opacity')).toEqual(['B'])
    expect(layout.animated('transform')).toEqual(['C'])
  })

  it('slides blocks back when a keyboard move is undone, and again on redo', () => {
    mount('A\n\nB\n\nC\n')
    moveBlocks(editor, blockRange(block('B')), -1)
    expect(layout.animated()).toEqual(['A', 'B'])
    editor.commands.undo()
    expect(layout.animated()).toEqual(['A', 'A', 'B', 'B'])
    editor.commands.redo()
    expect(layout.animated('transform')).toEqual(['A', 'A', 'A', 'B', 'B', 'B'])
  })

  it('leaves blocks alone when undo only changes text, though it unwraps', () => {
    layout.height = wrapping
    mount('A\n\nB\n\nC\n')
    editor.view.dispatch(editor.state.tr.insertText('typed long', 2))
    editor.commands.undo()
    expect(layout.animated()).toEqual([])
  })

  it('leaves blocks alone for other changes', () => {
    mount('A\n\nB\n')
    editor.view.dispatch(editor.state.tr.insert(afterBlock('A'), paragraphs('N')))
    expect(layout.animated()).toEqual([])
  })

  // Pasted blocks and the 2 they push down.
  it.each([
    [48, 50],
    [49, 0],
  ])('animates up to the batch limit in sight: %i pasted animate %i', (count, animated) => {
    mount('A\n\nB\n')
    paste(0, ...Array.from({ length: count }, (_, index) => `N${index}`))
    expect(layout.animated()).toHaveLength(animated)
  })

  it('leaves blocks alone when the change unfolds a section', () => {
    mount('# H\n\nA\n\nB\n', { extensions: [HeadingFolds.configure({ folded: ['1:0:H'] })] })
    const at = afterBlock('A')
    const tr = editor.state.tr.insert(at, paragraphs('N'))
    tr.setSelection(TextSelection.create(tr.doc, at + 1)).setMeta('uiEvent', 'paste')
    editor.view.dispatch(tr)
    expect(layout.animated()).toEqual([])
  })

  it('slides from where blocks showed when the view kept its place', () => {
    // ProseMirror scrolls the box by 30 px to keep the top of the view in place.
    const scroller = document.body.appendChild(document.createElement('div'))
    scroller.style.overflowY = 'auto'
    let scroll = 0
    Object.defineProperty(scroller, 'scrollTop', { get: () => scroll })
    mount('A\n\nB\n\nC\n\nD\n', { box: scroller.appendChild(document.createElement('div')) })
    editor.on('beforeTransaction', () => (scroll = 30))
    drop('C', 0)
    expect(layout.animated('transform')).toEqual(['A', 'B', 'C'])
  })
})
