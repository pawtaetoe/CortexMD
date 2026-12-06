// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { NodeSelection } from '@tiptap/pm/state'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  blockAt,
  blockRange,
  blocksMarkdown,
  canMoveBlocks,
  currentBlock,
  deleteBlocks,
  duplicateBlocks,
  moveBlocks,
  removeBlocks,
  startBlockDrag,
} from '../blockCommands.js'
import { BlockSelection } from '../blockSelection.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => editor?.destroy())

function open(markdown) {
  editor = new Editor({ extensions: createExtensions(), content: codec.parse(markdown) })
  return editor
}

const markdown = () => codec.serialize(editor.getJSON())

// Position just before the first occurrence of `text`.
function posOf(text) {
  let found = null
  editor.state.doc.descendants((node, pos) => {
    const at = node.isText ? node.text.indexOf(text) : -1
    if (at >= 0 && found === null) found = pos + at
  })
  return found
}

// The block holding `text`, with the caret placed in it.
function blockOf(text) {
  editor.commands.setTextSelection(posOf(text))
  return currentBlock(editor.state)
}

// The block holding `text` as a range, with the caret placed in it.
const rangeAt = (text) => blockRange(blockOf(text))

const caretText = () => editor.state.selection.$from.parent.textContent

describe('blockAt', () => {
  it('finds a top-level block from inside its text', () => {
    open('Alpha\n\nBeta\n')
    expect(blockAt(editor.state.doc, posOf('Beta')).node.textContent).toBe('Beta')
  })

  it('treats each list item as a block, the innermost first', () => {
    open('- outer\n  - inner\n')
    expect(blockAt(editor.state.doc, posOf('inner')).node.textContent).toBe('inner')
    expect(blockAt(editor.state.doc, posOf('outer')).node.type.name).toBe('listItem')
  })

  it('treats a callout’s paragraph as its own block, and a table as one block', () => {
    open('> [!TIP]\n> inside\n\n| a | b |\n| - | - |\n| c | d |\n')
    expect(blockAt(editor.state.doc, posOf('inside')).node.type.name).toBe('paragraph')
    expect(blockAt(editor.state.doc, posOf('c')).node.type.name).toBe('table')
  })

  it('treats a toggle’s title as the toggle, and each block in its body as its own', () => {
    open('<details>\n<summary>Title</summary>\n\nBody\n\n</details>\n')
    expect(blockAt(editor.state.doc, posOf('Title')).node.type.name).toBe('details')
    expect(blockAt(editor.state.doc, posOf('Body')).node.textContent).toBe('Body')
  })

  it('picks the block after a position between blocks, and none past the end', () => {
    open('Alpha\n\nBeta\n')
    const between = editor.state.doc.firstChild.nodeSize
    expect(blockAt(editor.state.doc, between).node.textContent).toBe('Beta')
    expect(blockAt(editor.state.doc, editor.state.doc.content.size)).toBeNull()
  })

  it('takes a selected atom block as the current block', () => {
    open('Alpha\n\n---\n\nBeta\n')
    const rule = editor.state.doc.firstChild.nodeSize
    editor.commands.setNodeSelection(rule)
    expect(currentBlock(editor.state).node.type.name).toBe('horizontalRule')
  })
})

describe('moveBlocks', () => {
  it('swaps a block with the one above or below, keeping the caret in it', () => {
    open('A\n\nB\n\nC\n')
    expect(moveBlocks(editor, rangeAt('B'), -1)).toBe(true)
    expect(markdown()).toBe('B\n\nA\n\nC\n')
    expect(caretText()).toBe('B')
    expect(moveBlocks(editor, rangeAt('B'), 1)).toBe(true)
    expect(moveBlocks(editor, rangeAt('B'), 1)).toBe(true)
    expect(markdown()).toBe('A\n\nC\n\nB\n')
  })

  it('does nothing at either end', () => {
    open('A\n\nB\n')
    expect(canMoveBlocks(editor.state.doc, rangeAt('A'), -1)).toBe(false)
    expect(moveBlocks(editor, rangeAt('A'), -1)).toBe(false)
    expect(moveBlocks(editor, rangeAt('B'), 1)).toBe(false)
    expect(markdown()).toBe('A\n\nB\n')
  })

  it('moves a list item within its list', () => {
    open('- one\n- two\n')
    moveBlocks(editor, rangeAt('two'), -1)
    expect(markdown()).toBe('- two\n- one\n')
  })

  it('undoes in one step', () => {
    open('A\n\nB\n')
    moveBlocks(editor, rangeAt('B'), -1)
    editor.commands.undo()
    expect(markdown()).toBe('A\n\nB\n')
  })
})

describe('moveBlocks motion', () => {
  const proto = HTMLElement.prototype
  const { animate, getBoundingClientRect, getClientRects } = proto
  let reduced

  // Each element shows 10 px tall below the one before it in the page, so order is place,
  // in a box showing all of them.
  beforeEach(() => {
    reduced = false
    window.matchMedia = vi.fn(() => ({ matches: reduced }))
    proto.animate = vi.fn(() => ({ cancel() {} }))
    proto.getBoundingClientRect = function () {
      const top = [...document.querySelectorAll('*')].indexOf(this) * 10
      return { top, left: 0, height: 10 }
    }
    proto.getClientRects = function () {
      return [this.getBoundingClientRect()]
    }
    Object.defineProperty(proto, 'clientHeight', { configurable: true, get: () => 10000 })
  })

  afterEach(() => {
    proto.animate = animate
    proto.getBoundingClientRect = getBoundingClientRect
    proto.getClientRects = getClientRects
    delete proto.clientHeight
  })

  const slid = () => proto.animate.mock.contexts.map((element) => element.textContent).sort()

  function mount(markdown) {
    editor = new Editor({
      element: document.body.appendChild(document.createElement('div')),
      extensions: createExtensions(),
      content: codec.parse(markdown),
    })
  }

  it('slides the moved block and the one it passed, not the rest', () => {
    mount('A\n\nB\n\nC\n')
    moveBlocks(editor, rangeAt('B'), -1)
    expect(slid()).toEqual(['A', 'B'])
  })

  it('slides a moved list item whole, not the items inside it', () => {
    mount('- one\n- two\n  - inner\n')
    moveBlocks(editor, rangeAt('two'), -1)
    expect(slid()).toEqual(['one', 'twoinner'])
  })

  it('with reduced motion fades in only the moved block', () => {
    reduced = true
    mount('A\n\nB\n\nC\n')
    moveBlocks(editor, rangeAt('B'), -1)
    expect(slid()).toEqual(['B'])
  })
})

describe('moveBlocks across quotes, callouts and toggles', () => {
  const TOGGLE = '<details>\n<summary>T</summary>\n\nin\n\n</details>\n'

  // Opens the toggle titled `title`, as a click on its button does.
  function openToggle(title) {
    const { pos } = blockOf(title)
    editor.view.dispatch(editor.state.tr.setNodeMarkup(pos, undefined, { open: true }))
  }

  it('steps up into a callout as its last block, then out above it', () => {
    open('> [!TIP]\n> one\n\nB\n')
    expect(moveBlocks(editor, rangeAt('B'), -1)).toBe(true)
    expect(markdown()).toBe('> [!TIP]\n> one\n>\n> B\n')
    expect(caretText()).toBe('B')
    moveBlocks(editor, rangeAt('B'), -1)
    expect(markdown()).toBe('> [!TIP]\n> B\n>\n> one\n')
    moveBlocks(editor, rangeAt('B'), -1)
    expect(markdown()).toBe('B\n\n> [!TIP]\n> one\n')
  })

  it('steps down into a quote as its first block, then out below it', () => {
    open('A\n\n> one\n')
    moveBlocks(editor, rangeAt('A'), 1)
    expect(markdown()).toBe('> A\n>\n> one\n')
    moveBlocks(editor, rangeAt('A'), 1)
    moveBlocks(editor, rangeAt('A'), 1)
    expect(markdown()).toBe('> one\n\nA\n')
    expect(caretText()).toBe('A')
  })

  it('enters an open toggle’s body and moves past a closed one whole', () => {
    open(`A\n\n${TOGGLE}`)
    moveBlocks(editor, rangeAt('A'), 1)
    expect(markdown()).toBe(`${TOGGLE}\nA\n`)
    openToggle('T')
    moveBlocks(editor, rangeAt('A'), -1)
    expect(markdown()).toBe('<details>\n<summary>T</summary>\n\nin\n\nA\n\n</details>\n')
    moveBlocks(editor, rangeAt('A'), -1)
    moveBlocks(editor, rangeAt('A'), -1)
    expect(markdown()).toBe(`A\n\n${TOGGLE}`)
  })

  it('steps one level at a time into nested containers', () => {
    open('> quoted\n>\n> > [!TIP]\n> > tip\n\nB\n')
    moveBlocks(editor, rangeAt('B'), -1)
    expect(markdown()).toBe('> quoted\n>\n> > [!TIP]\n> > tip\n>\n> B\n')
    moveBlocks(editor, rangeAt('B'), -1)
    expect(markdown()).toBe('> quoted\n>\n> > [!TIP]\n> > tip\n> >\n> > B\n')
  })

  it('removes a quote its last block leaves', () => {
    open('A\n\n> only\n')
    moveBlocks(editor, rangeAt('only'), -1)
    expect(markdown()).toBe('A\n\nonly\n')
    expect(caretText()).toBe('only')
  })

  it('keeps a callout or toggle its last block leaves, with an empty line', () => {
    open('> [!TIP] Title\n> only\n')
    moveBlocks(editor, rangeAt('only'), 1)
    expect(markdown()).toBe('> [!TIP] Title\n\nonly\n')
    editor.destroy()
    open(TOGGLE)
    moveBlocks(editor, rangeAt('in'), -1)
    expect(markdown()).toBe('in\n\n<details>\n<summary>T</summary>\n\n</details>\n')
  })

  it('fills the empty line of a callout or toggle a block steps back into', () => {
    open('> [!TIP] Title\n> only\n')
    moveBlocks(editor, rangeAt('only'), 1)
    moveBlocks(editor, rangeAt('only'), -1)
    expect(markdown()).toBe('> [!TIP] Title\n> only\n')
    expect(caretText()).toBe('only')
    editor.destroy()
    open(TOGGLE)
    moveBlocks(editor, rangeAt('in'), -1)
    openToggle('T')
    moveBlocks(editor, rangeAt('in'), 1)
    expect(markdown()).toBe(TOGGLE)
  })

  it('never steps out of a quote into the list item holding it', () => {
    open('- item\n\n  > q1\n  >\n  > q2\n- next\n')
    expect(canMoveBlocks(editor.state.doc, rangeAt('q1'), -1)).toBe(false)
    const selection = BlockSelection.create(editor.state.doc, blockOf('q1').pos, blockOf('q1').pos)
    editor.view.dispatch(editor.state.tr.setSelection(selection))
    expect(moveBlocks(editor, { from: selection.from, to: selection.to }, -1)).toBe(false)
    editor.destroy()
    open('- item\n\n  > only\n- next\n')
    expect(canMoveBlocks(editor.state.doc, rangeAt('only'), -1)).toBe(false)
    expect(canMoveBlocks(editor.state.doc, rangeAt('only'), 1)).toBe(false)
  })

  it('keeps list items in their list', () => {
    open('> [!TIP]\n> - one\n> - two\n')
    expect(canMoveBlocks(editor.state.doc, rangeAt('one'), -1)).toBe(false)
    expect(canMoveBlocks(editor.state.doc, rangeAt('two'), 1)).toBe(false)
  })

  it('moves selected blocks together, keeping them selected', () => {
    open('> one\n\nA\n\nB\n')
    const selection = BlockSelection.create(editor.state.doc, blockOf('A').pos, blockOf('B').pos)
    editor.view.dispatch(editor.state.tr.setSelection(selection))
    moveBlocks(editor, { from: selection.from, to: selection.to }, -1)
    expect(markdown()).toBe('> one\n>\n> A\n>\n> B\n')
    expect(editor.state.selection.blocks().map(({ node }) => node.textContent)).toEqual(['A', 'B'])
  })

  it('undoes a step out in one step', () => {
    open('> [!TIP]\n> one\n')
    moveBlocks(editor, rangeAt('one'), 1)
    editor.commands.undo()
    expect(markdown()).toBe('> [!TIP]\n> one\n')
  })

  it('undoes back-to-back moves one at a time', () => {
    open('> one\n>\n> two\n\nB\n')
    moveBlocks(editor, rangeAt('B'), -1)
    moveBlocks(editor, rangeAt('B'), -1)
    moveBlocks(editor, rangeAt('B'), -1)
    expect(markdown()).toBe('> B\n>\n> one\n>\n> two\n')
    editor.commands.undo()
    expect(markdown()).toBe('> one\n>\n> B\n>\n> two\n')
    editor.commands.undo()
    expect(markdown()).toBe('> one\n>\n> two\n>\n> B\n')
  })
})

describe('duplicateBlocks', () => {
  it('inserts a copy below with the caret in the copy', () => {
    open('A\n\nB\n')
    duplicateBlocks(editor, rangeAt('A'))
    expect(markdown()).toBe('A\n\nA\n\nB\n')
    expect(editor.state.selection.$from.index(0)).toBe(1)
  })

  it('copies a whole list item, nested items included', () => {
    open('- one\n  - sub\n- two\n')
    duplicateBlocks(editor, rangeAt('one'))
    expect(markdown()).toBe('- one\n  - sub\n- one\n  - sub\n- two\n')
  })
})

describe('deleteBlocks', () => {
  it('removes the block and puts the caret at the end of the one before', () => {
    open('Alpha\n\nBeta\n\nGamma\n')
    deleteBlocks(editor, rangeAt('Beta'))
    expect(markdown()).toBe('Alpha\n\nGamma\n')
    expect(caretText()).toBe('Alpha')
    expect(editor.state.selection.$from.parentOffset).toBe(5)
  })

  it('removes a list it leaves empty', () => {
    open('- only\n\nAfter\n')
    deleteBlocks(editor, rangeAt('only'))
    expect(markdown()).toBe('After\n')
  })

  it('leaves an empty note when the last block goes', () => {
    open('Only\n')
    deleteBlocks(editor, rangeAt('Only'))
    expect(markdown()).toBe('')
  })
})

describe('blocksMarkdown of one block', () => {
  it('copies a block on its own', () => {
    open('Intro\n\n## Plan **now**\n')
    expect(blocksMarkdown(codec, editor.state.doc, rangeAt('Plan'))).toBe('## Plan **now**\n')
  })

  it('keeps a numbered item’s number', () => {
    open('1. one\n2. two\n')
    expect(blocksMarkdown(codec, editor.state.doc, rangeAt('two'))).toBe('2. two\n')
  })

  it('keeps a to-do item’s checkbox', () => {
    open('- [x] done\n')
    expect(blocksMarkdown(codec, editor.state.doc, rangeAt('done'))).toBe('- [x] done\n')
  })
})

describe('blocksMarkdown', () => {
  // From the block holding `first` to the end of the one holding `last`.
  const rangeOf = (first, last) => ({
    from: blockOf(first).pos,
    to: blockRange(blockOf(last)).to,
  })

  it('writes several blocks apart from the rest of the note', () => {
    open('Intro\n\n## Plan\n\nStep\n\nEnd\n')
    expect(blocksMarkdown(codec, editor.state.doc, rangeOf('Plan', 'Step'))).toBe(
      '## Plan\n\nStep\n',
    )
  })

  it('numbers items from where they were in their list', () => {
    open('1. one\n2. two\n3. three\n')
    expect(blocksMarkdown(codec, editor.state.doc, rangeOf('two', 'three'))).toBe(
      '2. two\n3. three\n',
    )
  })
})

describe('removeBlocks', () => {
  it('removes the blocks in one transaction, leaving the caret before them', () => {
    open('Alpha\n\nBeta\n\nGamma\n')
    const range = blockRange(blockOf('Beta'))
    editor.view.dispatch(removeBlocks(editor.state.tr, range))
    expect(markdown()).toBe('Alpha\n\nGamma\n')
    expect(caretText()).toBe('Alpha')
  })
})

describe('startBlockDrag', () => {
  it('hands the block to ProseMirror as a move, with its Markdown text', () => {
    open('A\n\nB\n')
    const block = blockOf('B')
    const data = {}
    const transfer = {
      clearData: () => {},
      setData: (type, value) => (data[type] = value),
      effectAllowed: 'none',
    }
    startBlockDrag(editor.view, block, transfer)
    expect(editor.view.dragging.move).toBe(true)
    expect(editor.view.dragging.node).toBeInstanceOf(NodeSelection)
    expect(editor.view.dragging.node.from).toBe(block.pos)
    expect(editor.state.selection.from).toBe(block.pos)
    expect(data['text/plain']).toBe('B')
    expect(transfer.effectAllowed).toBe('copyMove')
  })
})
