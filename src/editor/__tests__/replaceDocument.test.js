// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'
import { replaceDocument } from '../replaceDocument.js'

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

describe('replaceDocument', () => {
  it('keeps the cursor beside the same text when lines are added above it', () => {
    open('First\n\nMine here\n')
    editor.commands.setTextSelection(posOf('here'))
    replaceDocument(editor, codec.parse('An agent added this\n\nFirst\n\nMine here\n'))
    expect(editor.state.selection.from).toBe(posOf('here'))
  })

  it('leaves the cursor where it was when the change is below it', () => {
    open('Mine here\n\nLast\n')
    editor.commands.setTextSelection(posOf('here'))
    const before = editor.state.selection.from
    replaceDocument(editor, codec.parse('Mine here\n\nLast, longer now\n'))
    expect(editor.state.selection.from).toBe(before)
  })

  it('applies changes to the kind of block, not just its text', () => {
    open('Intro\n\nPlain line\n\n```js\nx\n```\n')
    const next = '# Intro\n\n- Plain line\n- Another\n\n```js\nx + 1\n```\n'
    replaceDocument(editor, codec.parse(next))
    expect(markdown()).toBe(next)
  })

  it('keeps the change out of undo, so Undo steps back through the user’s own edits', () => {
    open('Mine\n')
    editor.commands.setTextSelection(posOf('Mine') + 4)
    editor.commands.insertContent('!')
    replaceDocument(editor, codec.parse('Agent line\n\nMine!\n'))
    editor.commands.undo()
    expect(markdown()).toBe('Agent line\n\nMine\n')
  })
})
