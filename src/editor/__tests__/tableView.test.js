// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => editor?.destroy())

describe('resizable table view', () => {
  it('drops a column width on screen once undo takes it away', () => {
    editor = new Editor({
      element: document.body.appendChild(document.createElement('div')),
      extensions: createExtensions(),
      content: codec.parse('| a   | b   |\n| --- | --- |\n| 1   | 2   |\n'),
    })
    const firstCells = []
    editor.state.doc.descendants((node, pos) => {
      if (node.type.spec.tableRole?.includes('cell') && editor.state.doc.resolve(pos).index() === 0)
        firstCells.push(pos)
    })
    const tr = editor.state.tr
    firstCells.forEach((pos) =>
      tr.setNodeMarkup(pos, null, { ...tr.doc.nodeAt(pos).attrs, colwidth: [200] }),
    )
    editor.view.dispatch(tr)
    const col = () => editor.view.dom.querySelector('col')
    expect(col().style.width).toBe('200px')
    editor.commands.undo()
    expect(col().style.width).toBe('')
  })
})
