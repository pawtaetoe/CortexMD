// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { MathEditing } from '../extensions/math.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => editor?.destroy())

// Types `text` into an empty note one key at a time, as input rules see typing.
function typed(text) {
  editor = new Editor({ extensions: [...createExtensions(), MathEditing], content: '' })
  const { view } = editor
  for (const char of text) {
    const { from, to } = view.state.selection
    const handled = view.someProp('handleTextInput', (handle) => handle(view, from, to, char))
    if (!handled) view.dispatch(view.state.tr.insertText(char, from, to))
  }
  return editor.state.doc.firstChild
}

// docs/03 §3, "Markdown Shortcuts".
describe('Markdown shortcuts', () => {
  it.each([
    ['# ', 'heading', { level: 1 }],
    ['## ', 'heading', { level: 2 }],
    ['### ', 'heading', { level: 3 }],
    ['- ', 'bulletList'],
    ['* ', 'bulletList'],
    ['1. ', 'orderedList'],
    ['[] ', 'taskList'],
    ['[ ] ', 'taskList'],
    ['> ', 'blockquote'],
    ['``` ', 'codeBlock'],
    ['---', 'horizontalRule'],
  ])('turns %j into a %s', (keys, type, attrs = {}) => {
    const block = typed(keys)
    expect(block.type.name).toBe(type)
    expect(block.attrs).toMatchObject(attrs)
  })

  it('turns $$ into a math block', () => {
    typed('$$ ')
    expect(codec.serialize(editor.getJSON())).toMatch(/^\$\$/)
  })

  it.each([
    ['**bold** ', 'bold'],
    ['*italic* ', 'italic'],
    ['`code` ', 'code'],
    ['~~strike~~ ', 'strike'],
  ])('styles %j as %s', (keys, mark) => {
    const block = typed(keys)
    expect(block.firstChild.marks.map((each) => each.type.name)).toEqual([mark])
  })
})
