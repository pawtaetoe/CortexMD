// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { blockAt, currentBlock } from '../blockCommands.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import { BlockSelection } from '../blockSelection.js'
import {
  TURN_INTO_ITEMS,
  isBlockType,
  turnBlockInto,
  turnBlocksInto,
  turnIntoItems,
  turnTargets,
} from '../turnInto.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => editor?.destroy())

function open(markdown) {
  editor?.destroy()
  editor = new Editor({ extensions: createExtensions(), content: codec.parse(markdown) })
  return editor
}

const markdown = () => codec.serialize(editor.getJSON())
const item = (id) => TURN_INTO_ITEMS.find((each) => each.id === id)
const ids = (items) => items.map((each) => each.id)
const ALL = ids(TURN_INTO_ITEMS)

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

// The first quote, callout or toggle itself, as its handle picks it.
function wrapperBlock(name) {
  let found = null
  editor.state.doc.descendants((node, pos) => {
    if (found === null && node.type.name === name) found = pos
  })
  return blockAt(editor.state.doc, found)
}

// Turns `block` into `id`, and checks the note reads back from the result as it is.
function turn(block, id) {
  expect(turnBlockInto(editor, block, item(id))).toBe(true)
  const result = markdown()
  expectReadsBack(result)
  return result
}

// A doc's blocks as Markdown keeps them: no toggle's open state, no empty last line.
function kept(doc) {
  const json = JSON.parse(
    JSON.stringify(doc.toJSON(), (key, value) => (key === 'open' ? undefined : value)),
  )
  const last = json.content.at(-1)
  return last?.type === 'paragraph' && !last.content ? json.content.slice(0, -1) : json.content
}

function expectReadsBack(result) {
  const back = editor.schema.nodeFromJSON(codec.parse(result))
  back.check()
  expect(kept(back)).toEqual(kept(editor.state.doc))
}

const checked = (blocks) =>
  ids(
    turnIntoItems(editor, blocks).filter((each) =>
      blocks.every((block) => isBlockType(editor.state.doc, block, each)),
    ),
  )

describe('turn a text block into', () => {
  it('offers every type for a paragraph, and checks its own', () => {
    open('Plain\n')
    const block = blockOf('Plain')
    expect(ids(turnIntoItems(editor, [block]))).toEqual(ALL)
    expect(checked([block])).toEqual(['text'])
  })

  it('checks a block away from the caret on that block itself', () => {
    open('Plain\n\n```\ncode\n```\n')
    const block = blockOf('Plain')
    blockOf('code')
    expect(ids(turnIntoItems(editor, [block]))).toEqual(ALL)
  })

  it('offers nothing for blocks without text of their own', () => {
    open('---\n')
    const rule = blockAt(editor.state.doc, 0)
    expect(rule.node.type.name).toBe('horizontalRule')
    expect(turnIntoItems(editor, [rule])).toEqual([])
  })

  it('keeps each line when code becomes text', () => {
    open('```\nfirst\nsecond\n```\n')
    turnBlockInto(editor, blockOf('first'), item('text'))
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
    expect(turn(block, 'heading2')).toBe('First\n\n## Second\n')
  })

  it('makes a heading’s text the title of a new toggle', () => {
    open('## Some **bold** plan\n')
    expect(turn(blockOf('Some'), 'toggle')).toBe(
      '<details>\n<summary>Some **bold** plan</summary>\n\n</details>\n',
    )
    expect(editor.state.doc.firstChild.attrs.open).toBe(true)
  })

  it('wraps a paragraph inside a callout in a list', () => {
    open('> [!INFO]\n> Point\n')
    expect(turn(blockOf('Point'), 'bulletList')).toBe('> [!INFO]\n> - Point\n')
  })
})

describe('turn a list item into', () => {
  it('any type at a list’s top level, checking its list’s type', () => {
    open('1. one\n')
    const block = blockOf('one')
    expect(ids(turnIntoItems(editor, [block]))).toEqual(ALL)
    expect(checked([block])).toEqual(['orderedList'])
  })

  it('any type when nested in another item, checking its list’s type', () => {
    open('- outer\n  - [ ] inner\n')
    const block = blockOf('inner')
    expect(ids(turnIntoItems(editor, [block]))).toEqual(ALL)
    expect(checked([block])).toEqual(['taskList'])
  })

  it('its own list type, changing nothing', () => {
    open('- one\n- two\n')
    expect(turn(blockOf('two'), 'bulletList')).toBe('- one\n- two\n')
  })

  it('another list type alone, keeping what is nested in it', () => {
    open('- a\n- b\n  - b1\n- c\n')
    expect(turn(blockOf('b'), 'taskList')).toBe('- a\n\n- [ ] b\n  - b1\n\n- c\n')
  })

  it('a bullet in a numbered list, which keeps its numbers', () => {
    open('1. a\n2. b\n3. c\n')
    expect(turn(blockOf('b'), 'bulletList')).toBe('1. a\n\n- b\n\n3. c\n')
  })

  it('a list type joining the list of that type next to it', () => {
    open('- [ ] a\n\n- b\n')
    expect(turn(blockOf('b'), 'taskList')).toBe('- [ ] a\n- [ ] b\n')
  })

  it('a bullet from a checked task', () => {
    open('- [x] done\n')
    expect(turn(blockOf('done'), 'bulletList')).toBe('- done\n')
  })

  it('a nested item’s list type, staying nested', () => {
    open('- outer\n  - x\n  - y\n')
    expect(turn(blockOf('y'), 'orderedList')).toBe('- outer\n  - x\n  1. y\n')
  })

  it('text between the items around it, its nested items after it', () => {
    open('- a\n- b\n  - b1\n- c\n')
    expect(turn(blockOf('b'), 'text')).toBe('- a\n\nb\n\n- b1\n- c\n')
  })

  it('a heading inside a callout', () => {
    open('> [!INFO]\n> - a\n')
    expect(turn(blockOf('a'), 'heading2')).toBe('> [!INFO]\n> ## a\n')
  })

  it('a quote holding its text and nested items', () => {
    open('- a\n  - a1\n')
    expect(turn(blockOf('a'), 'quote')).toBe('> a\n>\n> - a1\n')
  })

  it('a toggle titled with its text, its nested items inside', () => {
    open('- a\n  - a1\n')
    expect(turn(blockOf('a'), 'toggle')).toBe(
      '<details>\n<summary>a</summary>\n\n- a1\n\n</details>\n',
    )
  })

  it('nested text in the item above, between the items around it, its own after it', () => {
    open('- a\n  - x\n  - y\n    - y1\n  - z\n- b\n')
    expect(turn(blockOf('y'), 'text')).toBe('- a\n  - x\n\n  y\n  - y1\n  - z\n- b\n')
  })

  it('a nested heading first in the item above, a numbered list keeping its numbers', () => {
    open('- a\n  1. x\n  2. y\n')
    expect(turn(blockOf('x'), 'heading2')).toBe('- a\n  ## x\n  2. y\n')
  })

  it('nested code last in a task above', () => {
    open('- [ ] a\n  - x\n')
    expect(turn(blockOf('x'), 'codeBlock')).toBe('- [ ] a\n  ```\n  x\n  ```\n')
  })

  it('a nested quote, callout or toggle holding its text and nested items', () => {
    const note = '- a\n  - x\n    - x1\n'
    open(note)
    expect(turn(blockOf('x'), 'quote')).toBe('- a\n  > x\n  >\n  > - x1\n')
    open(note)
    expect(turn(blockOf('x'), 'callout')).toBe('- a\n  > [!INFO]\n  > x\n  >\n  > - x1\n')
    open(note)
    expect(turn(blockOf('x'), 'toggle')).toBe(
      '- a\n  <details>\n  <summary>x</summary>\n  \n  - x1\n  \n  </details>\n',
    )
  })

  // Item markers by list kind, numbered by `n`.
  const MARKERS = { bullet: () => '- ', numbered: (n) => `${n}. `, task: () => '- [ ] ' }
  // What an item's nested blocks are indented by, as Markdown is saved.
  const INDENTS = { bullet: '  ', numbered: '   ', task: '  ' }
  const pairs = Object.keys(MARKERS).flatMap((outer) =>
    Object.keys(MARKERS).map((inner) => [outer, inner]),
  )

  it.each(pairs)(
    'nested in a %s item, from a %s list, only types that read back',
    (outer, inner) => {
      const pad = INDENTS[outer]
      const mark = MARKERS[inner]
      open(
        `${MARKERS[outer](1)}a\n${pad}${mark(1)}x\n${pad}${mark(2)}y\n` +
          `${pad}${INDENTS[inner]}- y1\n${pad}${mark(3)}z\n`,
      )
      // As saved, which Markdown reads back the same.
      const note = markdown()
      expectReadsBack(note)
      for (const text of ['x', 'y', 'z']) {
        open(note)
        for (const id of ids(turnIntoItems(editor, [blockOf(text)]))) {
          open(note)
          turn(blockOf(text), id)
        }
      }
    },
  )

  it('a block that reads back apart from the items around it', () => {
    const note = '- a\n  1. x\n  2. y\n  3. z\n'
    open(note)
    expect(turn(blockOf('y'), 'quote')).toBe('- a\n  1. x\n\n  > y\n\n  3. z\n')
    open(note)
    expect(turn(blockOf('y'), 'toggle')).toBe(
      '- a\n  1. x\n  <details>\n  <summary>y</summary>\n  \n  </details>\n  3. z\n',
    )
    const ordered = '1. a\n   - x\n   - y\n'
    open(ordered)
    expect(turn(blockOf('x'), 'toggle')).toBe(
      '1. a\n   <details>\n   <summary>x</summary>\n   \n   </details>\n   - y\n',
    )
    open(ordered)
    expect(turn(blockOf('x'), 'codeBlock')).toBe('1. a\n   ```\n   x\n   ```\n   - y\n')
  })

  it('undoes a nested item’s turn in one step', () => {
    open('- a\n  - x\n  - y\n')
    turnBlockInto(editor, blockOf('x'), item('heading1'))
    editor.commands.undo()
    expect(markdown()).toBe('- a\n  - x\n  - y\n')
  })

  it('undoes in one step', () => {
    open('- a\n- b\n')
    turnBlockInto(editor, blockOf('b'), item('callout'))
    editor.commands.undo()
    expect(markdown()).toBe('- a\n- b\n')
  })
})

describe('turn selected blocks into', () => {
  // Selects the sibling blocks from `first` to `last`, each `{ node, pos }`.
  function select(first, last = first) {
    const selection = BlockSelection.create(editor.state.doc, first.pos, last.pos)
    editor.view.dispatch(editor.state.tr.setSelection(selection))
    return { from: selection.from, to: selection.to }
  }

  function turnAll(range, id) {
    expect(turnBlocksInto(editor, range, item(id))).toBe(true)
    const result = markdown()
    expectReadsBack(result)
    return result
  }

  const selectedTexts = () => {
    expect(editor.state.selection).toBeInstanceOf(BlockSelection)
    return editor.state.selection.blocks().map(({ node }) => node.textContent)
  }

  const targets = (range) => turnTargets(editor.state.doc, range)
  // The menu's items for the selection `range`.
  const offered = (range) => ids(turnIntoItems(editor, targets(range), range))
  const WRAPPER_IDS = ['toggle', 'quote', 'callout']

  it('offers only the types every block can take, checked when every block is one', () => {
    open('One\n\nTwo\n\n> - x\n')
    expect(offered(select(blockOf('One'), blockOf('Two')))).toEqual(ALL)
    expect(checked(targets(select(blockOf('One'), blockOf('Two'))))).toEqual(['text'])
    expect(offered(select(blockOf('One'), wrapperBlock('blockquote')))).toEqual(WRAPPER_IDS)
  })

  it('dry-runs one block of each kind for each type but a container', () => {
    open(Array.from({ length: 50 }, (_, i) => `Line ${i}\n`).join('\n'))
    const range = select(blockOf('Line 0'), blockOf('Line 49'))
    const can = vi.spyOn(editor, 'can')
    expect(offered(range)).toEqual(ALL)
    expect(can).toHaveBeenCalledTimes(ALL.length - WRAPPER_IDS.length)
  })

  it('offers only a container when one block has no text of its own', () => {
    open('One\n\n---\n')
    const rule = blockAt(editor.state.doc, editor.state.doc.firstChild.nodeSize)
    expect(offered(select(blockOf('One'), rule))).toEqual(WRAPPER_IDS)
  })

  it('offers a quote for text and a table, wrapping the table as it is', () => {
    open('One\n\n| a   | b   |\n| --- | --- |\n| 1   | 2   |\n')
    const range = select(blockOf('One'), wrapperBlock('table'))
    expect(offered(range)).toEqual(WRAPPER_IDS)
    expect(turnAll(range, 'quote')).toBe(
      '> One\n>\n> | a   | b   |\n> | --- | --- |\n> | 1   | 2   |\n',
    )
  })

  it('offers a toggle for code after the first block, not leading it', () => {
    open('One\n\n```\ncode\n```\n\nTwo\n')
    const middle = offered(select(blockOf('One'), blockOf('Two')))
    expect(middle).toEqual(expect.arrayContaining(WRAPPER_IDS))
    expect(offered(select(blockOf('code'), blockOf('Two')))).not.toContain('toggle')
  })

  it('one quote from items of a list nested in another item, staying in it', () => {
    open('- outer\n  - x\n  - y\n  - z\n')
    const range = select(blockOf('x'), blockOf('y'))
    expect(offered(range)).toEqual(ALL)
    expect(turnAll(range, 'quote')).toBe('- outer\n  > x\n  >\n  > y\n  - z\n')
    // Blocks in a list item are no blocks of their own, so the caret goes to its start.
    const { selection } = editor.state
    expect(selection).not.toBeInstanceOf(BlockSelection)
    expect(selection.$from.parent.textContent).toBe('x')
    editor.commands.undo()
    expect(markdown()).toBe('- outer\n  - x\n  - y\n  - z\n')
  })

  it('one quote from numbered items, the numbered item after it staying outside', () => {
    open('- outer\n  1. x\n  2. y\n  3. z\n')
    const range = select(blockOf('x'), blockOf('y'))
    expect(turnAll(range, 'quote')).toBe('- outer\n  > x\n  >\n  > y\n\n  3. z\n')
  })

  it('headings from items of a list nested in another item', () => {
    open('- outer\n  - x\n  - y\n')
    expect(turnAll(select(blockOf('x'), blockOf('y')), 'heading3')).toBe(
      '- outer\n  ### x\n  ### y\n',
    )
  })

  it('a list from paragraphs, its items selected, undoing in one step', () => {
    open('One\n\nTwo\n\nThree\n')
    expect(turnAll(select(blockOf('One'), blockOf('Three')), 'bulletList')).toBe(
      '- One\n- Two\n- Three\n',
    )
    expect(selectedTexts()).toEqual(['One', 'Two', 'Three'])
    editor.commands.undo()
    expect(markdown()).toBe('One\n\nTwo\n\nThree\n')
  })

  it('text from a paragraph and a whole list, each item its own block', () => {
    open('Intro\n\n- a\n- b\n')
    expect(turnAll(select(blockOf('Intro'), wrapperBlock('bulletList')), 'text')).toBe(
      'Intro\n\na\n\nb\n',
    )
    expect(selectedTexts()).toEqual(['Intro', 'a', 'b'])
  })

  it('text from items in the middle of a list, which splits around them', () => {
    open('1. a\n2. b\n3. c\n4. d\n')
    expect(turnAll(select(blockOf('b'), blockOf('c')), 'text')).toBe('1. a\n\nb\n\nc\n\n4. d\n')
    expect(selectedTexts()).toEqual(['b', 'c'])
  })

  it('another list type from every item of a list', () => {
    open('Intro\n\n- a\n- b\n')
    expect(turnAll(select(blockOf('a'), blockOf('b')), 'orderedList')).toBe('Intro\n\n1. a\n2. b\n')
    expect(selectedTexts()).toEqual(['a', 'b'])
  })

  // The one container the blocks became, as the selection holds it.
  const selectedWrapper = () => {
    expect(editor.state.selection).toBeInstanceOf(BlockSelection)
    return editor.state.selection.blocks().map(({ node }) => node.type.name)
  }

  it('one quote holding every block, selected, undoing in one step', () => {
    open('One\n\nTwo\n\nThree\n')
    expect(turnAll(select(blockOf('One'), blockOf('Three')), 'quote')).toBe(
      '> One\n>\n> Two\n>\n> Three\n',
    )
    expect(selectedWrapper()).toEqual(['blockquote'])
    editor.commands.undo()
    expect(markdown()).toBe('One\n\nTwo\n\nThree\n')
  })

  it('one toggle titled with the first block’s text', () => {
    open('## Plan\n\nOne\n\nTwo\n')
    expect(turnAll(select(blockOf('Plan'), blockOf('Two')), 'toggle')).toBe(
      '<details>\n<summary>Plan</summary>\n\nOne\n\nTwo\n\n</details>\n',
    )
    expect(selectedWrapper()).toEqual(['details'])
  })

  it('one toggle with an empty title when the first block is a list', () => {
    open('- a\n- b\n\nOne\n')
    expect(turnAll(select(wrapperBlock('bulletList'), blockOf('One')), 'toggle')).toBe(
      '<details>\n<summary></summary>\n\n- a\n- b\n\nOne\n\n</details>\n',
    )
  })

  it('one callout keeping a whole selected list a list', () => {
    open('Intro\n\n- a\n- b\n')
    expect(turnAll(select(blockOf('Intro'), wrapperBlock('bulletList')), 'callout')).toBe(
      '> [!INFO]\n> Intro\n>\n> - a\n> - b\n',
    )
  })

  it('one quote from items in the middle of a list, which splits around it', () => {
    open('1. a\n2. b\n   - b1\n3. c\n4. d\n')
    expect(turnAll(select(blockOf('b'), blockOf('c')), 'quote')).toBe(
      '1. a\n\n> b\n>\n> - b1\n>\n> c\n\n4. d\n',
    )
    expect(selectedWrapper()).toEqual(['blockquote'])
  })

  it('one callout holding the blocks of a selected quote, not the quote', () => {
    open('One\n\n> a\n>\n> b\n')
    expect(turnAll(select(blockOf('One'), wrapperBlock('blockquote')), 'callout')).toBe(
      '> [!INFO]\n> One\n>\n> a\n>\n> b\n',
    )
  })

  it('one quote led by a callout’s title', () => {
    open('> [!TIP] Title\n> body\n\nAfter\n')
    expect(turnAll(select(wrapperBlock('callout'), blockOf('After')), 'quote')).toBe(
      '> Title\n>\n> body\n>\n> After\n',
    )
  })

  it('one callout keeping the kind and title of the callout leading it', () => {
    open('> [!WARNING] Careful\n> body\n\nOne\n')
    expect(turnAll(select(wrapperBlock('callout'), blockOf('One')), 'callout')).toBe(
      '> [!WARNING] Careful\n> body\n>\n> One\n',
    )
  })

  it('one callout of the kind of a callout after the first block, its title a line', () => {
    open('One\n\n> [!TIP] Hint\n> body\n')
    expect(turnAll(select(blockOf('One'), wrapperBlock('callout')), 'callout')).toBe(
      '> [!TIP]\n> One\n>\n> Hint\n>\n> body\n',
    )
  })

  it('one toggle staying closed when a closed toggle leads it', () => {
    open('<details>\n<summary>Sum</summary>\n\nbody\n\n</details>\n\nAfter\n')
    const toggle = wrapperBlock('details')
    editor.view.dispatch(editor.state.tr.setNodeAttribute(toggle.pos, 'open', false))
    expect(turnAll(select(toggle, blockOf('After')), 'toggle')).toBe(
      '<details>\n<summary>Sum</summary>\n\nbody\n\nAfter\n\n</details>\n',
    )
    expect(editor.state.doc.firstChild.attrs.open).toBe(false)
  })

  it('no line for an empty toggle title after the first block', () => {
    open('One\n\n<details>\n<summary></summary>\n\nbody\n\n</details>\n')
    expect(turnAll(select(blockOf('One'), wrapperBlock('details')), 'quote')).toBe(
      '> One\n>\n> body\n',
    )
  })

  it('nothing when every block already is that type', () => {
    open('> a\n\n> b\n')
    const first = wrapperBlock('blockquote')
    const last = blockAt(editor.state.doc, first.node.nodeSize)
    expect(turnAll(select(first, last), 'quote')).toBe('> a\n\n> b\n')
  })

  it('headings, changing only the blocks not already one', () => {
    open('# One\n\nTwo\n')
    expect(turnAll(select(blockOf('One'), blockOf('Two')), 'heading1')).toBe('# One\n\n# Two\n')
    expect(selectedTexts()).toEqual(['One', 'Two'])
  })

  it('a list joining the list before them, with the caret in the first', () => {
    open('- a\n\nOne\n\nTwo\n')
    expect(turnAll(select(blockOf('One'), blockOf('Two')), 'bulletList')).toBe(
      '- a\n- One\n- Two\n',
    )
    const { selection } = editor.state
    expect(selection).not.toBeInstanceOf(BlockSelection)
    expect(selection.$from.parent.textContent).toBe('One')
  })
})

describe('turn a quote, callout or toggle into', () => {
  it('any type, checking its own', () => {
    open('> a\n')
    const block = wrapperBlock('blockquote')
    expect(ids(turnIntoItems(editor, [block]))).toEqual(ALL)
    expect(checked([block])).toEqual(['quote'])
  })

  it('only a quote, callout or toggle when it starts with a list', () => {
    open('> - x\n')
    expect(ids(turnIntoItems(editor, [wrapperBlock('blockquote')]))).toEqual([
      'toggle',
      'quote',
      'callout',
    ])
  })

  it('a callout, keeping every block', () => {
    open('> a\n>\n> b\n')
    expect(turn(wrapperBlock('blockquote'), 'callout')).toBe('> [!INFO]\n> a\n>\n> b\n')
  })

  it('a quote, the callout’s title becoming its first line', () => {
    open('> [!TIP] Title\n> body\n')
    expect(turn(wrapperBlock('callout'), 'quote')).toBe('> Title\n>\n> body\n')
  })

  it('text, its blocks following it', () => {
    open('Intro\n\n> a\n>\n> b\n')
    expect(turn(wrapperBlock('blockquote'), 'text')).toBe('Intro\n\na\n\nb\n')
  })

  it('a list of its first line, the rest following it', () => {
    open('> a\n>\n> b\n')
    expect(turn(wrapperBlock('blockquote'), 'bulletList')).toBe('- a\n\nb\n')
  })

  it('a list joining the list after it', () => {
    open('> a\n>\n> - b\n')
    expect(turn(wrapperBlock('blockquote'), 'bulletList')).toBe('- a\n- b\n')
  })

  it('a toggle titled with the callout’s title', () => {
    open('> [!WARNING] Careful\n> body\n')
    expect(turn(wrapperBlock('callout'), 'toggle')).toBe(
      '<details>\n<summary>Careful</summary>\n\nbody\n\n</details>\n',
    )
  })

  // A toggle's summary holds styled text only, so the page link is left out.
  it('text, quote or toggle keeping the Markdown of the callout’s title', () => {
    const note = '> [!TIP] Some **bold** `code` [[Link]] title\n> body\n'
    const title = 'Some **bold** `code` [[Link]] title'
    open(note)
    expect(turn(wrapperBlock('callout'), 'text')).toBe(`${title}\n\nbody\n`)
    open(note)
    expect(turn(wrapperBlock('callout'), 'quote')).toBe(`> ${title}\n>\n> body\n`)
    open(note)
    expect(turn(wrapperBlock('callout'), 'toggle')).toBe(
      '<details>\n<summary>Some **bold** `code`  title</summary>\n\nbody\n\n</details>\n',
    )
  })

  it('text keeping a callout title that reads as another block as it shows', () => {
    open('> [!NOTE] 1. Intro\n> body\n')
    turnBlockInto(editor, wrapperBlock('callout'), item('text'))
    expect(editor.state.doc.firstChild.type.name).toBe('paragraph')
    expect(editor.state.doc.firstChild.textContent).toBe('1. Intro')
  })

  it('no toggle when it starts with code', () => {
    open('> ```\n> x\n> ```\n')
    expect(ids(turnIntoItems(editor, [wrapperBlock('blockquote')]))).not.toContain('toggle')
  })

  it('text from a toggle: its title, then its body', () => {
    open('<details>\n<summary>Title</summary>\n\nBody\n\n</details>\n')
    expect(turn(blockOf('Title'), 'text')).toBe('Title\n\nBody\n')
  })

  it('a heading from an empty toggle, leaving no empty line', () => {
    open('<details>\n<summary>Title</summary>\n\n</details>\n')
    expect(turn(blockOf('Title'), 'heading1')).toBe('# Title\n')
  })

  it('a callout from a toggle, holding its title and body', () => {
    open('<details>\n<summary>Title</summary>\n\nBody\n\n</details>\n')
    expect(turn(blockOf('Title'), 'callout')).toBe('> [!INFO]\n> Title\n>\n> Body\n')
  })
})

describe('a source block, Markdown nested past what is laid out', () => {
  const source = '> - [[Plan]]'
  const deep = `${'> '.repeat(100)}${source}\n`

  // Its own block, moved out to the top of the page.
  function openSource() {
    open(deep)
    let node
    editor.state.doc.descendants((each) => {
      if (each.attrs.source) node = each
    })
    const { tr, doc } = editor.state
    editor.view.dispatch(tr.replaceWith(0, doc.content.size, node))
    return blockAt(editor.state.doc, 0)
  }

  it('turns only into a quote or callout', () => {
    const block = openSource()
    expect(ids(turnIntoItems(editor, [block]))).toEqual(['quote', 'callout'])
  })

  it.each([
    ['quote', `> ${source}\n`],
    ['callout', `> [!INFO]\n> ${source}\n`],
  ])('keeps its links in a %s', (id, expected) => {
    const block = openSource()
    expect(turnBlockInto(editor, block, item(id))).toBe(true)
    expect(markdown()).toBe(expected)
  })
})
