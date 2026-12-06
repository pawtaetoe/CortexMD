// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { NodeSelection } from '@tiptap/pm/state'
import { afterEach, describe, expect, it } from 'vitest'
import {
  TURN_INTO_ITEMS,
  blockAt,
  blockMarkdown,
  blockRange,
  blocksMarkdown,
  canMoveBlock,
  currentBlock,
  deleteBlock,
  duplicateBlock,
  isBlockType,
  moveBlock,
  removeBlocks,
  startBlockDrag,
  turnBlockInto,
  turnIntoItems,
} from '../blockCommands.js'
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

const caretText = () => editor.state.selection.$from.parent.textContent
const ids = (items) => items.map((item) => item.id)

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

describe('moveBlock', () => {
  it('swaps a block with the one above or below, keeping the caret in it', () => {
    open('A\n\nB\n\nC\n')
    expect(moveBlock(editor, blockOf('B'), -1)).toBe(true)
    expect(markdown()).toBe('B\n\nA\n\nC\n')
    expect(caretText()).toBe('B')
    expect(moveBlock(editor, blockOf('B'), 1)).toBe(true)
    expect(moveBlock(editor, blockOf('B'), 1)).toBe(true)
    expect(markdown()).toBe('A\n\nC\n\nB\n')
  })

  it('does nothing at either end', () => {
    open('A\n\nB\n')
    expect(canMoveBlock(editor.state.doc, blockOf('A'), -1)).toBe(false)
    expect(moveBlock(editor, blockOf('A'), -1)).toBe(false)
    expect(moveBlock(editor, blockOf('B'), 1)).toBe(false)
    expect(markdown()).toBe('A\n\nB\n')
  })

  it('moves a list item within its list', () => {
    open('- one\n- two\n')
    moveBlock(editor, blockOf('two'), -1)
    expect(markdown()).toBe('- two\n- one\n')
  })

  it('undoes in one step', () => {
    open('A\n\nB\n')
    moveBlock(editor, blockOf('B'), -1)
    editor.commands.undo()
    expect(markdown()).toBe('A\n\nB\n')
  })
})

describe('duplicateBlock', () => {
  it('inserts a copy below with the caret in the copy', () => {
    open('A\n\nB\n')
    duplicateBlock(editor, blockOf('A'))
    expect(markdown()).toBe('A\n\nA\n\nB\n')
    expect(editor.state.selection.$from.index(0)).toBe(1)
  })

  it('copies a whole list item, nested items included', () => {
    open('- one\n  - sub\n- two\n')
    duplicateBlock(editor, blockOf('one'))
    expect(markdown()).toBe('- one\n  - sub\n- one\n  - sub\n- two\n')
  })
})

describe('deleteBlock', () => {
  it('removes the block and puts the caret at the end of the one before', () => {
    open('Alpha\n\nBeta\n\nGamma\n')
    deleteBlock(editor, blockOf('Beta'))
    expect(markdown()).toBe('Alpha\n\nGamma\n')
    expect(caretText()).toBe('Alpha')
    expect(editor.state.selection.$from.parentOffset).toBe(5)
  })

  it('removes a list it leaves empty', () => {
    open('- only\n\nAfter\n')
    deleteBlock(editor, blockOf('only'))
    expect(markdown()).toBe('After\n')
  })

  it('leaves an empty note when the last block goes', () => {
    open('Only\n')
    deleteBlock(editor, blockOf('Only'))
    expect(markdown()).toBe('')
  })
})

describe('turn into', () => {
  it('offers every type for a paragraph, and checks its own', () => {
    open('Plain\n')
    const block = blockOf('Plain')
    const offered = turnIntoItems(editor, block)
    expect(ids(offered)).toEqual(ids(TURN_INTO_ITEMS))
    expect(ids(offered.filter((item) => isBlockType(block, item)))).toEqual(['text'])
  })

  it('offers nothing for list items or blocks that are not text', () => {
    open('- item\n\n---\n')
    expect(turnIntoItems(editor, blockOf('item'))).toEqual([])
    const rule = blockAt(editor.state.doc, editor.state.doc.firstChild.nodeSize)
    expect(rule.node.type.name).toBe('horizontalRule')
    expect(turnIntoItems(editor, rule)).toEqual([])
  })

  it('keeps each line when code becomes text', () => {
    open('```\nfirst\nsecond\n```\n')
    const text = TURN_INTO_ITEMS.find((item) => item.id === 'text')
    turnBlockInto(editor, blockOf('first'), text)
    const paragraph = editor.state.doc.firstChild
    expect(paragraph.type.name).toBe('paragraph')
    expect(paragraph.content.content.map((node) => node.type.name)).toEqual([
      'text',
      'hardBreak',
      'text',
    ])
  })

  it('changes the whole block, wherever the caret was', () => {
    open('First\n\nSecond\n')
    const block = blockOf('Second')
    editor.commands.setTextSelection(1)
    const heading = TURN_INTO_ITEMS.find((item) => item.id === 'heading2')
    turnBlockInto(editor, block, heading)
    expect(markdown()).toBe('First\n\n## Second\n')
  })

  it('makes a heading’s text the title of a new toggle', () => {
    open('## Some **bold** plan\n')
    const toggle = TURN_INTO_ITEMS.find((item) => item.id === 'toggle')
    turnBlockInto(editor, blockOf('Some'), toggle)
    expect(markdown()).toBe('<details>\n<summary>Some **bold** plan</summary>\n\n</details>\n')
    expect(editor.state.doc.firstChild.attrs.open).toBe(true)
  })

  it('wraps a paragraph inside a callout in a list', () => {
    open('> [!INFO]\n> Point\n')
    const bullets = TURN_INTO_ITEMS.find((item) => item.id === 'bulletList')
    turnBlockInto(editor, blockOf('Point'), bullets)
    expect(markdown()).toBe('> [!INFO]\n> - Point\n')
  })
})

describe('blockMarkdown', () => {
  it('copies a block on its own', () => {
    open('Intro\n\n## Plan **now**\n')
    expect(blockMarkdown(codec, editor.state.doc, blockOf('Plan'))).toBe('## Plan **now**\n')
  })

  it('keeps a numbered item’s number', () => {
    open('1. one\n2. two\n')
    expect(blockMarkdown(codec, editor.state.doc, blockOf('two'))).toBe('2. two\n')
  })

  it('keeps a to-do item’s checkbox', () => {
    open('- [x] done\n')
    expect(blockMarkdown(codec, editor.state.doc, blockOf('done'))).toBe('- [x] done\n')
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
