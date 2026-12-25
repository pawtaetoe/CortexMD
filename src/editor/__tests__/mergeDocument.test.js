// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import { mergeDocument, mergedDocument } from '../mergeDocument.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => editor?.destroy())

function open(markdown) {
  editor = new Editor({ extensions: createExtensions(), content: codec.parse(markdown) })
}

const markdown = () => codec.serialize(editor.getJSON())
const merge = (base, theirs) => mergeDocument(editor, codec.parse(base), codec.parse(theirs))

describe('mergeDocument', () => {
  it.each([
    ['nothing changed elsewhere', 'A\n\nHel\n', 'A\n\nHel\n', 'A\n\nHello\n', 'A\n\nHello\n'],
    ['nothing typed', 'A\n\nB\n', 'A\n\nX\n\nB\n', 'A\n\nB\n', 'A\n\nX\n\nB\n'],
    [
      'edits above and below',
      'A\n\nHel\n\nB\n',
      'X\n\nA\n\nHel\n\nB2\n\nY\n',
      'A\n\nHello\n\nB\n',
      'X\n\nA\n\nHello\n\nB2\n\nY\n',
    ],
    [
      'both adding at the end, theirs first',
      'A\n',
      'A\n\nTheirs\n',
      'A\n\nMine\n',
      'A\n\nTheirs\n\nMine\n',
    ],
    [
      'a comment on the paragraph typed in and split',
      'The launch is ready.\n',
      'The <mark data-c="c1">launch</mark> is ready.\n',
      'The launch is ready. More.\n\nNext\n',
      'The <mark data-c="c1">launch</mark> is ready. More.\n\nNext\n',
    ],
    [
      'a comment on the last word, with text typed right after it',
      'Is ready\n',
      'Is <mark data-c="c1">ready</mark>\n',
      'Is ready now\n',
      'Is <mark data-c="c1">ready</mark> now\n',
    ],
    [
      'other items of one list',
      '- [ ] one\n- [ ] two\n- [ ] three\n',
      '- [x] one\n- [ ] two\n- [ ] three\n- [ ] four\n',
      '- [ ] one\n- [ ] two and more\n- [ ] three\n',
      '- [x] one\n- [ ] two and more\n- [ ] three\n- [ ] four\n',
    ],
    [
      'other cells of one table',
      '| a | b |\n| --- | --- |\n| c | d |\n',
      '| a | b |\n| --- | --- |\n| c2 | d |\n',
      '| a | b |\n| --- | --- |\n| c | d2 |\n',
      '| a | b |\n| --- | --- |\n| c2 | d2 |\n',
    ],
    ['a block deleted elsewhere', 'A\n\nB\n\nC\n', 'A\n\nC\n', 'A\n\nB\n\nC2\n', 'A\n\nC2\n'],
    [
      'the same line repeated',
      'A\n\nA\n\nA\n',
      'A\n\nA\n\nA\n\nA\n',
      'A!\n\nA\n\nA\n',
      'A!\n\nA\n\nA\n\nA\n',
    ],
    ['a page that was empty', '', 'Theirs\n', 'Mine\n', 'Theirs\n\nMine\n'],
  ])('merges %s', (_, base, theirs, mine, merged) => {
    open(mine)
    expect(merge(base, theirs)).toBe(true)
    expect(markdown()).toBe(codec.serialize(codec.parse(merged)))
    const left = mergedDocument(
      editor.schema.nodeFromJSON(codec.parse(mine)),
      codec.parse(base),
      codec.parse(theirs),
    )
    expect(codec.serialize(left.toJSON())).toBe(markdown())
  })

  it.each([
    ['the same word', 'One\n', 'Two\n', 'Three\n'],
    ['words in a block deleted elsewhere', 'A\n\nB\n', 'A\n', 'A\n\nBee\n'],
    ['words in a block turned into another kind', 'A\n', '# A\n', 'Ay\n'],
  ])('changes nothing when both changed %s', (_, base, theirs, mine) => {
    open(mine)
    expect(merge(base, theirs)).toBe(false)
    expect(markdown()).toBe(mine)
  })

  it('keeps the cursor and the empty line under it with edits on both sides', () => {
    open('A\n\nB\n')
    editor.commands.insertContentAt(3, { type: 'paragraph' })
    editor.commands.setTextSelection(4)
    expect(merge('A\n\nB\n', 'X\n\nA\n\nB2\n')).toBe(true)
    editor.commands.insertContent('typed')
    expect(markdown()).toBe('X\n\nA\n\ntyped\n\nB2\n')
  })

  it('leaves an open toggle open as a comment comes in on its text', () => {
    const base = '<details>\n<summary>More</summary>\n\nInside here\n\n</details>\n'
    const theirs = base.replace('Inside', '<mark data-c="c1">Inside</mark>')
    open(base)
    editor.view.dispatch(editor.state.tr.setNodeAttribute(0, 'open', true))
    expect(merge(base, theirs)).toBe(true)
    expect(editor.state.doc.firstChild.attrs.open).toBe(true)
    expect(markdown()).toBe(theirs)
  })

  it('leaves the user’s undo steps to their own edits', () => {
    open('A\n')
    editor.commands.setTextSelection(2)
    editor.commands.insertContent('!')
    merge('A\n', 'X\n\nA\n')
    editor.commands.undo()
    expect(markdown()).toBe('X\n\nA\n')
  })
})
