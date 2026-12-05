// @vitest-environment jsdom
import { Editor, Extension } from '@tiptap/core'
import { Plugin, TextSelection } from '@tiptap/pm/state'
import { afterEach, describe, expect, it } from 'vitest'
import { BlockSelection } from '../blockSelection.js'
import { BlockKeys } from '../extensions/blockKeys.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => editor?.destroy())

function open(markdownText, extra = []) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: [...createExtensions(), BlockKeys, ...extra],
    content: codec.parse(markdownText),
  })
}

const markdown = () => codec.serialize(editor.getJSON())
// Caret at the first occurrence of `text`.
function caretAt(text) {
  let found = null
  editor.state.doc.descendants((node, pos) => {
    if (found === null && node.isText && node.text.includes(text)) {
      found = pos + node.text.indexOf(text)
    }
  })
  editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, found)))
}
// Presses `key`; `Mod` is Ctrl here, since jsdom is not an Apple platform.
function press(key, { shift = false, mod = false } = {}) {
  const event = new KeyboardEvent('keydown', { key, shiftKey: shift, ctrlKey: mod })
  return editor.view.someProp('handleKeyDown', (f) => f(editor.view, event))
}
const selectedText = () => {
  const { selection } = editor.state
  return selection instanceof BlockSelection
    ? selection.blocks().map(({ node }) => node.textContent)
    : null
}
const highlighted = () =>
  [...editor.view.dom.querySelectorAll('.is-block-selected')].map((el) => el.textContent)

describe('block selection', () => {
  it('selects the caret’s block with Esc, shown as selected', () => {
    open('One\n\nTwo\n\nThree\n')
    caretAt('Two')
    expect(press('Escape')).toBe(true)
    expect(selectedText()).toEqual(['Two'])
    expect(highlighted()).toEqual(['Two'])
  })

  it('selects the list item, not the whole list, inside a list', () => {
    open('- a\n- b\n- c\n')
    caretAt('b')
    press('Escape')
    expect(selectedText()).toEqual(['b'])
  })

  it('grows and shrinks with Shift+↑/↓, stopping at the last sibling', () => {
    open('One\n\nTwo\n\nThree\n')
    caretAt('Two')
    press('Escape')
    press('ArrowDown', { shift: true })
    expect(selectedText()).toEqual(['Two', 'Three'])
    expect(press('ArrowDown', { shift: true })).toBe(true)
    expect(selectedText()).toEqual(['Two', 'Three'])
    press('ArrowUp', { shift: true })
    press('ArrowUp', { shift: true })
    expect(selectedText()).toEqual(['One', 'Two'])
  })

  it('deletes the selected blocks with Backspace', () => {
    open('One\n\nTwo\n\nThree\n')
    caretAt('One')
    press('Escape')
    press('ArrowDown', { shift: true })
    press('Backspace')
    expect(markdown()).toBe('Three\n')
  })

  it('moves the selected blocks together, keeping them selected', () => {
    open('One\n\nTwo\n\nThree\n')
    caretAt('One')
    press('Escape')
    press('ArrowDown', { shift: true })
    press('ArrowDown', { shift: true, mod: true })
    expect(markdown()).toBe('Three\n\nOne\n\nTwo\n')
    expect(selectedText()).toEqual(['One', 'Two'])
  })

  it('duplicates the selected blocks after them', () => {
    open('One\n\nTwo\n\nThree\n')
    caretAt('One')
    press('Escape')
    press('ArrowDown', { shift: true })
    press('d', { mod: true })
    expect(markdown()).toBe('One\n\nTwo\n\nOne\n\nTwo\n\nThree\n')
  })

  it('goes back to typing at the end of the last block reached with Enter', () => {
    open('One\n\nTwo\n')
    caretAt('One')
    press('Escape')
    press('ArrowDown', { shift: true })
    press('Enter')
    const { selection } = editor.state
    expect(selection).toBeInstanceOf(TextSelection)
    expect(selection.$head.parent.textContent).toBe('Two')
    expect(selection.$head.parentOffset).toBe(3)
  })

  it('leaves Esc to an open / or [[ menu', () => {
    const OpenMenu = Extension.create({
      name: 'openMenu',
      addProseMirrorPlugins: () => [
        new Plugin({ state: { init: () => ({ active: true, query: '' }), apply: (_, v) => v } }),
      ],
    })
    open('One\n', [OpenMenu])
    caretAt('One')
    expect(press('Escape')).toBeFalsy()
    expect(selectedText()).toBeNull()
  })
})

describe('BlockSelection', () => {
  it('only spans siblings', () => {
    open('Intro\n\n- a\n- b\n')
    const { doc } = editor.state
    const listStart = doc.child(0).nodeSize
    expect(BlockSelection.create(doc, 0, listStart)).not.toBeNull()
    // The first list item sits inside the list, not beside the intro.
    expect(BlockSelection.create(doc, 0, listStart + 1)).toBeNull()
    // Inside a paragraph is not a block start.
    expect(BlockSelection.create(doc, 1)).toBeNull()
  })

  it('follows its blocks when text is typed above them', () => {
    open('One\n\nTwo\n')
    caretAt('Two')
    press('Escape')
    editor.view.dispatch(editor.state.tr.insertText('Zero ', 1))
    expect(selectedText()).toEqual(['Two'])
  })

  it('copies as the Markdown of its blocks', () => {
    open('One\n\nTwo\n\nThree\n')
    caretAt('One')
    press('Escape')
    press('ArrowDown', { shift: true })
    const content = editor.state.selection.content().content.toJSON()
    expect(codec.serialize({ type: 'doc', content })).toBe('One\n\nTwo\n')
  })
})
