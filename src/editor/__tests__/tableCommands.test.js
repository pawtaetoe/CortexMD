// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import {
  appendLines,
  canDeleteLine,
  clearLine,
  deleteLine,
  duplicateLine,
  insertLine,
  removeEmptyEnd,
} from '../tableCommands.js'
import { caretLines, lineItems, runLineItem } from '../tableMenu.js'

const codec = new MarkdownCodec()
const TABLE = '| a   | b   |\n| --- | --- |\n| 1   | 2   |\n'
let editor

afterEach(() => editor?.destroy())

function open(markdown = TABLE) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: createExtensions(),
    content: codec.parse(markdown),
  })
}

const markdown = () => codec.serialize(editor.getJSON())
const row = (kind, index) => ({ tablePos: 0, kind, index })

describe('table row and column edits', () => {
  it('insert an empty row or column where asked', () => {
    open()
    insertLine(editor, row('row', 1), 1)
    expect(markdown()).toBe('| a   | b   |\n| --- | --- |\n|     |     |\n| 1   | 2   |\n')
    insertLine(editor, row('column', 0), 0)
    expect(markdown()).toBe(
      '|     | a   | b   |\n| --- | --- | --- |\n|     |     |     |\n|     | 1   | 2   |\n',
    )
  })

  it('add several at the end, then take back only the empty ones', () => {
    open()
    appendLines(editor, row('row'), 3)
    expect(markdown().trim().split('\n')).toHaveLength(6)
    removeEmptyEnd(editor, row('row'), 5)
    expect(markdown()).toBe(TABLE)
    appendLines(editor, row('column'), 2)
    removeEmptyEnd(editor, row('column'), 2)
    expect(markdown()).toBe(TABLE)
  })

  it('duplicate a body row, and a header row as a body row', () => {
    open()
    duplicateLine(editor, row('row', 1))
    expect(markdown()).toBe(TABLE + '| 1   | 2   |\n')
    open()
    duplicateLine(editor, row('row', 0))
    expect(markdown()).toBe('| a   | b   |\n| --- | --- |\n| a   | b   |\n| 1   | 2   |\n')
  })

  it('duplicate a column beside itself', () => {
    open()
    duplicateLine(editor, row('column', 0))
    expect(markdown()).toBe('| a   | a   | b   |\n| --- | --- | --- |\n| 1   | 1   | 2   |\n')
  })

  it('clear a line but keep its cells', () => {
    open()
    clearLine(editor, row('column', 1))
    expect(markdown()).toBe('| a   |     |\n| --- | --- |\n| 1   |     |\n')
  })

  it('delete a line, but never the header row or the last body row', () => {
    open('| a   | b   |\n| --- | --- |\n| 1   | 2   |\n| 3   | 4   |\n')
    const { doc } = editor.state
    expect(canDeleteLine(doc, row('row', 0))).toBe(false)
    deleteLine(editor, row('row', 1))
    expect(markdown()).toBe(TABLE.replace('1   | 2', '3   | 4'))
    expect(deleteLine(editor, row('row', 1))).toBe(false)
    deleteLine(editor, row('column', 0))
    expect(markdown()).toBe('| b   |\n| --- |\n| 4   |\n')
    expect(deleteLine(editor, row('column', 0))).toBe(false)
  })

  it('say how many empty lines they took back, keeping ones with an image', () => {
    open(`${TABLE}| ![[a.png]] |     |\n`)
    expect(removeEmptyEnd(editor, row('row'), 3)).toBe(0)
    appendLines(editor, row('row'), 2)
    expect(removeEmptyEnd(editor, row('row'), 5)).toBe(2)
  })

  it('keep header cells in the first row only, even from a header-only table', () => {
    open('| a   | b   |\n| --- | --- |\n')
    insertLine(editor, row('column', 0), 0)
    appendLines(editor, row('column'), 1)
    appendLines(editor, row('row'), 1)
    const types = editor
      .getJSON()
      .content[0].content.map((each) => each.content.map((cell) => cell.type))
    expect(types).toEqual([
      ['tableHeader', 'tableHeader', 'tableHeader', 'tableHeader'],
      ['tableCell', 'tableCell', 'tableCell', 'tableCell'],
    ])
  })

  it('find the caret’s row and column, for the block menu', () => {
    open()
    let cellPos = null
    editor.state.doc.descendants((node, pos) => {
      if (node.type.name === 'tableCell' && node.textContent === '2') cellPos = pos
    })
    editor.commands.setTextSelection(cellPos + 2)
    const lines = caretLines(editor.state)
    expect(lines).toEqual({
      row: { tablePos: 0, kind: 'row', index: 1 },
      column: { tablePos: 0, kind: 'column', index: 1 },
    })
    expect(
      lineItems(editor.state.doc, lines.row).find((item) => item.id === 'row:delete'),
    ).toMatchObject({ disabled: true })
    expect(runLineItem(editor, lines, 'column:duplicate')).toBe(true)
    expect(markdown()).toBe('| a   | b   | b   |\n| --- | --- | --- |\n| 1   | 2   | 2   |\n')
    expect(runLineItem(editor, lines, 'duplicate')).toBe(false)
  })

  it('undo each edit in one step', () => {
    open()
    duplicateLine(editor, row('column', 0))
    editor.commands.undo()
    expect(markdown()).toBe(TABLE)
  })
})
