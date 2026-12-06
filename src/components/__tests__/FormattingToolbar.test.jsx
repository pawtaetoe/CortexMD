// @vitest-environment jsdom
import { EditorContent, useEditor } from '@tiptap/react'
import { StrictMode, act, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../../editor/extensions/index.js'
import { MarkdownCodec } from '../../editor/markdownCodec.js'
import { replaceDocument } from '../../editor/replaceDocument.js'
import { FormattingToolbar } from '../FormattingToolbar.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true
const LINE = { left: 0, top: 0, right: 0, bottom: 16, width: 0, height: 16, x: 0, y: 0 }
Range.prototype.getClientRects = () => [LINE]
Range.prototype.getBoundingClientRect = () => LINE
Element.prototype.scrollIntoView = () => {}

const codec = new MarkdownCodec()
let root, container, editor

function Harness({ markdown }) {
  const instance = useEditor({
    extensions: createExtensions(),
    content: codec.parse(markdown),
  })
  useEffect(() => {
    editor = instance
  }, [instance])
  return (
    <>
      <EditorContent editor={instance} />
      <FormattingToolbar editor={instance} />
    </>
  )
}

beforeEach(async () => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  editor = null
})

async function mount(markdown) {
  await act(async () =>
    root.render(
      <StrictMode>
        <Harness markdown={markdown} />
      </StrictMode>,
    ),
  )
}

const markdown = () => codec.serialize(editor.getJSON())
const toolbar = () => document.querySelector('[role="toolbar"]')
const button = (name) =>
  [...document.querySelectorAll('button')].find(
    (element) => (element.getAttribute('aria-label') ?? element.textContent).trim() === name,
  )

async function selectText(text) {
  let from = null
  editor.state.doc.descendants((node, pos) => {
    const at = node.isText ? node.text.indexOf(text) : -1
    if (at >= 0 && from === null) from = pos + at
  })
  await act(async () => {
    editor.commands.focus()
    editor.commands.setTextSelection({ from, to: from + text.length })
  })
  await vi.waitFor(() => expect(toolbar()).not.toBeNull())
}

const click = (element) => act(() => element.click())

describe('FormattingToolbar', () => {
  it('appears over selected text and toggles a style, showing it as pressed', async () => {
    await mount('Some plain words\n')
    await selectText('plain')
    click(button('Bold'))
    expect(markdown()).toBe('Some **plain** words\n')
    await vi.waitFor(() => expect(button('Bold').getAttribute('aria-pressed')).toBe('true'))
  })

  it('links the selection from the address field', async () => {
    await mount('Read the docs\n')
    await selectText('docs')
    click(button('Link'))
    const field = document.querySelector('#link-field')
    expect(document.activeElement).toBe(field)
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    act(() => {
      setter.call(field, 'example.com')
      field.dispatchEvent(new Event('input', { bubbles: true }))
    })
    act(() => {
      field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    })
    expect(markdown()).toBe('Read the [docs](https://example.com)\n')
  })

  it('turns the block into a heading', async () => {
    await mount('Some plain words\n')
    await selectText('plain')
    click(button('Turn into ▾'))
    const heading = [...document.querySelectorAll('[role="menu"] [data-item]')].find((element) =>
      element.textContent.includes('Heading 1'),
    )
    click(heading)
    expect(markdown()).toBe('# Some plain words\n')
  })

  it('turns a list item into a quote, keeping the selection', async () => {
    await mount('- an item here\n')
    await selectText('item')
    click(button('Turn into ▾'))
    const quote = [...document.querySelectorAll('[role="menu"] [data-item]')].find((element) =>
      element.textContent.includes('Quote'),
    )
    click(quote)
    expect(markdown()).toBe('> an item here\n')
    const { from, to } = editor.state.selection
    expect(editor.state.doc.textBetween(from, to)).toBe('item')
  })

  it('turns nothing when the note changed while the menu was open', async () => {
    await mount('- aa\n- bb\n- cc\n')
    await selectText('bb')
    click(button('Turn into ▾'))
    const text = [...document.querySelectorAll('[role="menu"] [data-item]')].find((element) =>
      element.textContent.includes('Text'),
    )
    const changed = 'Intro paragraph\n\n- aa\n- bb\n- cc\n'
    await act(async () => replaceDocument(editor, codec.parse(changed)))
    click(text)
    expect(markdown()).toBe(changed)
    expect(document.querySelector('[role="menu"]')).toBeNull()
  })
})
