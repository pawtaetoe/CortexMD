// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it } from 'vitest'
import { blockAt, currentBlock } from '../blockCommands.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import { TURN_INTO_ITEMS, isBlockType, turnBlockInto, turnIntoItems } from '../turnInto.js'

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

// Turns `block` into `id`, and checks the result reads back as the same Markdown.
function turn(block, id) {
  expect(turnBlockInto(editor, block, item(id))).toBe(true)
  const result = markdown()
  expect(codec.serialize(codec.parse(result))).toBe(result)
  return result
}

const checked = (block) =>
  ids(turnIntoItems(editor, block).filter((each) => isBlockType(editor.state.doc, block, each)))

describe('turn a text block into', () => {
  it('offers every type for a paragraph, and checks its own', () => {
    open('Plain\n')
    const block = blockOf('Plain')
    expect(ids(turnIntoItems(editor, block))).toEqual(ALL)
    expect(checked(block)).toEqual(['text'])
  })

  it('offers nothing for blocks without text of their own', () => {
    open('---\n')
    const rule = blockAt(editor.state.doc, 0)
    expect(rule.node.type.name).toBe('horizontalRule')
    expect(turnIntoItems(editor, rule)).toEqual([])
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
    expect(ids(turnIntoItems(editor, block))).toEqual(ALL)
    expect(checked(block)).toEqual(['orderedList'])
  })

  it('only another list type when nested in another item', () => {
    open('- outer\n  - inner\n')
    expect(ids(turnIntoItems(editor, blockOf('inner')))).toEqual([
      'bulletList',
      'orderedList',
      'taskList',
    ])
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

  it('undoes in one step', () => {
    open('- a\n- b\n')
    turnBlockInto(editor, blockOf('b'), item('callout'))
    editor.commands.undo()
    expect(markdown()).toBe('- a\n- b\n')
  })
})

describe('turn a quote, callout or toggle into', () => {
  it('any type, checking its own', () => {
    open('> a\n')
    const block = wrapperBlock('blockquote')
    expect(ids(turnIntoItems(editor, block))).toEqual(ALL)
    expect(checked(block)).toEqual(['quote'])
  })

  it('only a quote, callout or toggle when it starts with a list', () => {
    open('> - x\n')
    expect(ids(turnIntoItems(editor, wrapperBlock('blockquote')))).toEqual([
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
    expect(ids(turnIntoItems(editor, wrapperBlock('blockquote')))).not.toContain('toggle')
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
