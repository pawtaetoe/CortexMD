// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it } from 'vitest'
import { blockAt, currentBlock } from '../blockCommands.js'
import { clickBelow } from '../clickBelow.js'
import { BlockKeys } from '../extensions/blockKeys.js'
import { HEADING_FOLDS_KEY, HeadingFolds, isFolded } from '../extensions/headingFolds.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import { BlockSelection } from '../blockSelection.js'
import { TURN_INTO_ITEMS, turnBlockInto, turnBlocksInto, turnIntoItems } from '../turnInto.js'

// Editor interaction invariants (docs/05 §5); BlockHandle.test.jsx covers the drag.
const codec = new MarkdownCodec()
let editor

afterEach(() => {
  editor?.destroy()
  document.body.replaceChildren()
})

// Attached to the page, so it can take focus; folds as the note editor does.
function open(content, folded = []) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: [...createExtensions(), BlockKeys, HeadingFolds.configure({ folded })],
    content: typeof content === 'string' ? codec.parse(content) : content,
  })
  return editor
}

const markdown = () => codec.serialize(editor.getJSON())
const item = (id) => TURN_INTO_ITEMS.find((each) => each.id === id)

// Caret `offset` characters into the text block holding `text`.
function caretIn(text, offset) {
  let found = null
  editor.state.doc.descendants((node, pos) => {
    if (found === null && node.isTextblock && node.textContent === text) found = pos + 1
  })
  editor.commands.setTextSelection(found + offset)
}

const caret = () => {
  const { $from, empty } = editor.state.selection
  return { empty, text: $from.parent.textContent, offset: $from.parentOffset }
}

describe('Turn into keeps the caret at the same text offset', () => {
  const TEXT = 'Hello world'
  const kinds = TURN_INTO_ITEMS.map((each) => each.id).filter((id) => id !== 'text')

  it.each(kinds)('from text to %s', (id) => {
    open(`${TEXT}\n`)
    caretIn(TEXT, 6)
    turnBlockInto(editor, currentBlock(editor.state), item(id))
    expect(caret()).toEqual({ empty: true, text: TEXT, offset: 6 })
  })

  it.each(['text', 'heading1', 'toggle', 'quote', 'callout', 'bulletList'])(
    'from a heading to %s',
    (id) => {
      open(`## ${TEXT}\n`)
      caretIn(TEXT, 3)
      turnBlockInto(editor, currentBlock(editor.state), item(id))
      expect(caret()).toEqual({ empty: true, text: TEXT, offset: 3 })
    },
  )

  it.each([
    ['a quote', `> ${TEXT}\n`],
    ['a callout', `> [!TIP]\n> ${TEXT}\n`],
    ['a toggle', `<details>\n<summary>Title</summary>\n\n${TEXT}\n\n</details>\n`],
  ])('for a paragraph inside %s', (_name, source) => {
    open(source)
    caretIn(TEXT, 9)
    for (const id of ['heading2', 'text', 'callout', 'quote', 'bulletList']) {
      const offered = turnIntoItems(editor, [currentBlock(editor.state)]).map((each) => each.id)
      expect(offered).toContain(id)
      turnBlockInto(editor, currentBlock(editor.state), item(id))
      expect(caret()).toEqual({ empty: true, text: TEXT, offset: 9 })
    }
  })

  it.each(kinds)('from a list item to %s', (id) => {
    open(`- ${TEXT}\n  - nested\n`)
    caretIn(TEXT, 6)
    turnBlockInto(editor, currentBlock(editor.state), item(id))
    expect(caret()).toEqual({ empty: true, text: TEXT, offset: 6 })
  })

  it.each(['bulletList', 'orderedList', 'taskList'])('from a nested item to %s', (id) => {
    open(`- outer\n  - ${TEXT}\n`)
    caretIn(TEXT, 2)
    turnBlockInto(editor, currentBlock(editor.state), item(id))
    expect(caret()).toEqual({ empty: true, text: TEXT, offset: 2 })
  })

  // The quote or callout itself, as its handle picks it, with the caret in its text.
  const wrapper = () => blockAt(editor.state.doc, editor.state.selection.$from.before(1))
  const wrappers = [
    ['a quote', `> ${TEXT}\n>\n> after\n`],
    ['a callout', `> [!TIP]\n> ${TEXT}\n>\n> after\n`],
  ]
  it.each(wrappers.flatMap(([name, source]) => kinds.map((id) => [name, id, source])))(
    'from %s to %s',
    (_name, id, source) => {
      open(source)
      caretIn(TEXT, 7)
      turnBlockInto(editor, wrapper(), item(id))
      expect(caret()).toEqual({ empty: true, text: TEXT, offset: 7 })
    },
  )

  it.each(TURN_INTO_ITEMS.map((each) => each.id))('from a toggle’s title to %s', (id) => {
    open(`<details>\n<summary>${TEXT}</summary>\n\nBody\n\n</details>\n`)
    caretIn(TEXT, 5)
    turnBlockInto(editor, currentBlock(editor.state), item(id))
    expect(caret()).toEqual({ empty: true, text: TEXT, offset: 5 })
  })

  it.each(['text', 'bulletList', 'toggle', 'callout'])(
    'in a quote’s later block, turning the quote to %s',
    (id) => {
      open(`> First\n>\n> ${TEXT}\n`)
      caretIn(TEXT, 4)
      turnBlockInto(editor, wrapper(), item(id))
      expect(caret()).toEqual({ empty: true, text: TEXT, offset: 4 })
    },
  )

  it('counts only the text a toggle title keeps', () => {
    open({
      type: 'doc',
      content: [
        {
          type: 'paragraph',
          content: [
            { type: 'text', text: 'one' },
            { type: 'hardBreak' },
            { type: 'text', text: 'two' },
          ],
        },
      ],
    })
    // After "one", the break and "t".
    editor.commands.setTextSelection(1 + 5)
    turnBlockInto(editor, currentBlock(editor.state), item('toggle'))
    expect(caret()).toEqual({ empty: true, text: 'onetwo', offset: 4 })
  })

  it('puts the caret at the start when it was outside the block', () => {
    open(`First\n\n${TEXT}\n`)
    caretIn(TEXT, 4)
    const block = currentBlock(editor.state)
    caretIn('First', 2)
    turnBlockInto(editor, block, item('heading1'))
    expect(caret()).toEqual({ empty: true, text: TEXT, offset: 0 })
  })
})

describe('Turn into keeps folds', () => {
  const folds = () => HEADING_FOLDS_KEY.getState(editor.state).folded
  const headingPos = () => {
    let found = null
    editor.state.doc.descendants((node, pos) => {
      if (found === null && node.type.name === 'heading') found = pos
    })
    return found
  }
  const turnQuote = (id) => {
    const quote = blockAt(editor.state.doc, 0)
    turnBlockInto(editor, quote, item(id))
  }

  it.each([
    [
      'its first block',
      'callout',
      '> ## Plan\n>\n> hidden\n',
      '> [!INFO]\n> ## Plan\n>\n> hidden\n',
    ],
    ['a later block', 'text', '> lead\n>\n> ## Plan\n>\n> hidden\n', 'lead\n\n## Plan\n\nhidden\n'],
  ])('of a heading as %s of a quote turned to %s', (_name, id, source, expected) => {
    open(source, ['2:0:Plan'])
    caretIn('Plan', 0)
    expect(isFolded(editor.state, headingPos())).toBe(true)
    turnQuote(id)
    expect(markdown()).toBe(expected)
    expect(isFolded(editor.state, headingPos())).toBe(true)
  })

  it('of headings in each of several blocks turned at once', () => {
    open('Intro\n\n> ## Plan\n>\n> a\n\n> ## Next\n>\n> b\n', ['2:0:Plan', '2:0:Next'])
    const { doc } = editor.state
    const last = doc.content.size - doc.lastChild.nodeSize
    const selection = BlockSelection.create(doc, 0, last)
    editor.view.dispatch(editor.state.tr.setSelection(selection))
    turnBlocksInto(editor, { from: selection.from, to: selection.to }, item('callout'))
    expect(markdown()).toBe(
      '> [!INFO]\n> Intro\n\n> [!INFO]\n> ## Plan\n>\n> a\n\n> [!INFO]\n> ## Next\n>\n> b\n',
    )
    expect(folds()).toHaveLength(2)
    editor.state.doc.descendants((node, pos) => {
      if (node.type.name === 'heading') expect(isFolded(editor.state, pos)).toBe(true)
    })
  })

  it('but not of a heading that changes type', () => {
    open('> ## Plan\n>\n> hidden\n', ['2:0:Plan'])
    caretIn('Plan', 0)
    turnQuote('text')
    expect(markdown()).toBe('Plan\n\nhidden\n')
    expect(folds()).toEqual([])
  })
})

describe('a click below the last block', () => {
  // jsdom has no layout: the editor's bottom edge is at 0.
  const press = (init = {}) =>
    clickBelow(
      editor.view,
      new MouseEvent('mousedown', { button: 0, clientY: 40, cancelable: true, ...init }),
    )

  const expectTrailingCaret = () => {
    const { $from, empty } = editor.state.selection
    expect(empty).toBe(true)
    expect($from.depth).toBe(1)
    expect($from.parent.type.name).toBe('paragraph')
    expect($from.parent.content.size).toBe(0)
    expect($from.index(0)).toBe(editor.state.doc.childCount - 1)
  }

  it.each([
    ['toggle', '<details>\n<summary>Title</summary>\n\nBody\n\n</details>\n'],
    ['callout', '> [!INFO]\n> Body\n'],
    ['quote', '> Body\n'],
    ['bulleted list', '- one\n- two\n'],
    ['to-do list', '- [ ] one\n'],
    ['table', '| a | b |\n| - | - |\n| c | d |\n'],
    ['code block', '```\ncode\n```\n'],
    ['text', 'Body\n'],
  ])('after a %s adds an empty paragraph at the top level', (_name, source) => {
    open(source)
    const blocks = editor.state.doc.childCount
    expect(press()).toBe(true)
    expect(editor.state.doc.childCount).toBe(blocks + 1)
    expectTrailingCaret()
    expect(editor.view.hasFocus()).toBe(true)
  })

  it('reuses an empty paragraph already at the end', () => {
    open('> [!INFO]\n> Body\n')
    press()
    const blocks = editor.state.doc.childCount
    editor.commands.setTextSelection(3)
    expect(press()).toBe(true)
    expect(editor.state.doc.childCount).toBe(blocks)
    expectTrailingCaret()
  })

  // The new line belongs to the last section in the Markdown, so it shows that section.
  const text = (words) => ({ type: 'paragraph', content: [{ type: 'text', text: words }] })
  const head = { type: 'heading', attrs: { level: 2 }, content: [{ type: 'text', text: 'Head' }] }
  it.each([
    ['hiding blocks', [text('Hidden')], 1],
    ['hiding an empty line', [text('Hidden'), { type: 'paragraph' }], 0],
  ])('after a folded last section %s unfolds it', (_name, section, added) => {
    open({ type: 'doc', content: [text('Intro'), head, ...section] }, ['2:0:Head'])
    caretIn('Intro', 0)
    const heading = editor.state.doc.child(0).nodeSize
    expect(isFolded(editor.state, heading)).toBe(true)
    const blocks = editor.state.doc.childCount
    expect(press()).toBe(true)
    expect(editor.state.doc.childCount).toBe(blocks + added)
    expectTrailingCaret()
    expect(isFolded(editor.state, heading)).toBe(false)
  })

  it('leaves the file as it was until something is typed', () => {
    open('> [!INFO]\n> Body\n')
    press()
    expect(markdown()).toBe('> [!INFO]\n> Body\n')
    editor.commands.insertContent('After')
    expect(markdown()).toBe('> [!INFO]\n> Body\n\nAfter\n')
  })

  it('ignores presses on the text and other buttons', () => {
    open('> [!INFO]\n> Body\n')
    const before = editor.state
    expect(press({ clientY: 0 })).toBe(false)
    expect(press({ button: 2 })).toBe(false)
    expect(editor.state).toBe(before)
  })

  it('ignores presses while the note is read-only', () => {
    open('Body\n')
    editor.setEditable(false)
    expect(press()).toBe(false)
    expect(editor.state.doc.childCount).toBe(1)
  })
})
