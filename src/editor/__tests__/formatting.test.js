// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import { EDIT_MATH } from '../extensions/math.js'
import { canFormat, normalizeHref, selectionToMath, setLink } from '../formatting.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
let editor

afterEach(() => editor?.destroy())

function open(markdown) {
  editor = new Editor({
    element: document.createElement('div'),
    extensions: createExtensions(),
    content: codec.parse(markdown),
  })
}

const markdown = () => codec.serialize(editor.getJSON())

// Selects the first occurrence of `text`.
function select(text) {
  let from = null
  editor.state.doc.descendants((node, pos) => {
    const at = node.isText ? node.text.indexOf(text) : -1
    if (at >= 0 && from === null) from = pos + at
  })
  editor.commands.setTextSelection({ from, to: from + text.length })
}

describe('canFormat', () => {
  it('applies to text selected in one paragraph', () => {
    open('Some plain words\n')
    select('plain')
    expect(canFormat(editor.state)).toBe(true)
  })

  it('does not apply to a caret, code, a selection across blocks, or a selected block', () => {
    open('One\n\nTwo\n\n```\ncode here\n```\n\n---\n')
    editor.commands.setTextSelection(2)
    expect(canFormat(editor.state)).toBe(false)
    select('code')
    expect(canFormat(editor.state)).toBe(false)
    editor.commands.setTextSelection({ from: 2, to: 7 })
    expect(canFormat(editor.state)).toBe(false)
    let rule = null
    editor.state.doc.forEach((node, pos) => {
      if (node.type.name === 'horizontalRule') rule = pos
    })
    editor.commands.setNodeSelection(rule)
    expect(canFormat(editor.state)).toBe(false)
  })
})

describe('normalizeHref', () => {
  it.each([
    ['example.com/page', 'https://example.com/page'],
    ['  https://example.com  ', 'https://example.com'],
    ['mailto:me@example.com', 'mailto:me@example.com'],
    ['#section', '#section'],
    ['   ', ''],
  ])('%j becomes %j', (input, expected) => {
    expect(normalizeHref(input)).toBe(expected)
  })
})

describe('setLink', () => {
  it('links the selection', () => {
    open('Read the docs today\n')
    select('docs')
    setLink(editor, 'example.com')
    expect(markdown()).toBe('Read the [docs](https://example.com) today\n')
  })

  it('changes and then removes the whole link the caret is in', () => {
    open('Read the [docs](https://old.example) today\n')
    select('oc')
    setLink(editor, 'https://new.example')
    expect(markdown()).toBe('Read the [docs](https://new.example) today\n')
    setLink(editor, '')
    expect(markdown()).toBe('Read the docs today\n')
  })

  it('refuses a script address', () => {
    open('Click here\n')
    select('here')
    expect(setLink(editor, 'javascript:alert(1)')).toBe(false)
    expect(markdown()).toBe('Click here\n')
  })
})

describe('links written in a note', () => {
  it('refuses schemes no app opens', () => {
    open('Some plain words\n')
    select('plain')
    expect(setLink(editor, 'obsidian://x')).toBe(false)
    expect(setLink(editor, 'ftp://x.y')).toBe(false)
    expect(markdown()).toBe('Some plain words\n')
  })

  it.each([
    '[a](obsidian://x)\n',
    '<obsidian://x>\n',
    '![a](slack://x)\n',
    '![a](https://x.y/i.png)\n',
    '![a](img/x.png)\n',
    '[a][r]\n\n[r]: obsidian://x\n',
    '[a](JaVaScript:alert(1))\n',
    '[a](java&#115;cript:x)\n',
    '[a](data:text/html,x)\n',
    '[a](file:///etc)\n',
  ])('shows %j as text, with nothing to open, and saves it as written', (written) => {
    open(written)
    expect(editor.view.dom.querySelector('a, img')).toBeNull()
    expect(editor.view.dom.textContent).toBe(written.replaceAll('\n', ''))
    expect(markdown()).toBe(written)
  })

  it('opens no link the document holds with such an address', () => {
    open('[a](https://x.y)\n')
    const doc = JSON.parse(JSON.stringify(editor.getJSON()).replace('https://x.y', 'ftp://x.y'))
    editor.commands.setContent(doc)
    expect(editor.view.dom.querySelector('a').getAttribute('href')).toBe('')
  })

  it.each(['javascript:alert(1)', 'JaVaScRiPt:alert(1)', 'data:text/html,x', 'vbscript:x'])(
    'never draws %s as a live address',
    (href) => {
      open(`[click](${href})\n`)
      const anchors = [...editor.view.dom.querySelectorAll('a')]
      for (const anchor of anchors) {
        expect(anchor.getAttribute('href') ?? '').not.toMatch(/^\s*(javascript|data|vbscript):/i)
      }
    },
  )

  it('keeps a web address live', () => {
    open('[site](https://example.com)\n')
    expect(editor.view.dom.querySelector('a').getAttribute('href')).toBe('https://example.com')
  })
})

describe('selectionToMath', () => {
  it('turns the selected text into inline math and asks to edit it', () => {
    open('Area is pi r^2 here\n')
    const edits = vi.fn()
    editor.on(EDIT_MATH, edits)
    select('pi r^2')
    selectionToMath(editor)
    expect(markdown()).toBe('Area is $pi r^2$ here\n')
    expect(edits).toHaveBeenCalledWith({ pos: 9 })
  })
})
