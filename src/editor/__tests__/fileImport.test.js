// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createExtensions } from '../extensions/index.js'
import {
  FileImport,
  MAX_FILE_BYTES,
  importSpot,
  setFileImporter,
} from '../extensions/fileImport.js'
import { MarkdownCodec } from '../markdownCodec.js'

const codec = new MarkdownCodec()
const serialize = (doc) => codec.serialize(doc)
let editor

afterEach(() => editor?.destroy())

// A vault stand-in: inserts the embed line before body line `at`, as vault-core does.
function vaultInsert(body, at, line) {
  const lines = body.split('\n').slice(0, -1)
  if (at === null) return `${body}\n${line}\n`
  return [...lines.slice(0, at), line, '', ...lines.slice(at)].join('\n') + '\n'
}

function open(markdownText, { importFile = null, onError = vi.fn() } = {}) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: [...createExtensions(), FileImport.configure({ serialize, onError })],
    content: codec.parse(markdownText),
  })
  setFileImporter(editor, importFile)
  return onError
}

const body = () => codec.serialize(editor.getJSON())
const file = (name, size = 3) => new File([new Uint8Array(size)], name)

// Stores files as `<n>.png` and answers with what the vault would hold.
function fakeImport(log = []) {
  return vi.fn(async (bytes, name, spot) => {
    const disk = body()
    const at = spot.line()
    const src = `00000000000${log.length}.png`
    log.push({ name, at, disk: vaultInsert(disk, at, `![[${src}${name ? `|${name}` : ''}]]`) })
    await Promise.resolve()
    spot.insert({ src, name })
  })
}

function paste(files) {
  const event = new Event('paste', { bubbles: true, cancelable: true })
  event.clipboardData = { files, getData: () => '', types: ['Files'] }
  editor.view.dom.dispatchEvent(event)
}

describe('importSpot', () => {
  it('puts the embed after the block holding the caret, on the line after its blank', () => {
    open('One\n\nTwo\n\nThree\n')
    const two = editor.state.doc.child(0).nodeSize + 2
    expect(importSpot(editor.state.doc, two, serialize)).toEqual({
      boundary: editor.state.doc.child(0).nodeSize + editor.state.doc.child(1).nodeSize,
      line: 4,
    })
  })

  it('appends after the last block', () => {
    open('One\n\nTwo\n')
    expect(importSpot(editor.state.doc, editor.state.doc.content.size, serialize).line).toBe(null)
  })
})

describe('FileImport', () => {
  it('embeds a pasted image where the vault put it, without its clipboard name', async () => {
    const log = []
    open('One\n\nTwo\n\nThree\n', { importFile: fakeImport(log) })
    editor.commands.setTextSelection(2)
    paste([file('image.png')])
    await vi.waitFor(() => expect(log).toHaveLength(1))
    await vi.waitFor(() => expect(body()).toBe(log[0].disk))
    expect(log[0].name).toBeNull()
    expect(body()).toBe('One\n\n![[000000000000.png]]\n\nTwo\n\nThree\n')
  })

  it('embeds several files in order, keeping their names', async () => {
    const log = []
    open('One\n', { importFile: fakeImport(log) })
    editor.commands.setTextSelection(2)
    paste([file('a.pdf'), file('b.docx')])
    await vi.waitFor(() => expect(log).toHaveLength(2))
    await vi.waitFor(() =>
      expect(body()).toBe('One\n\n![[000000000000.png]]\n\n![[000000000001.png]]\n'),
    )
  })

  it('keeps the embed at its spot when the text changes during the import', async () => {
    let release
    const importFile = vi.fn(async (bytes, name, spot) => {
      spot.line()
      await new Promise((resolve) => {
        release = resolve
      })
      spot.insert({ src: '000000000000.png', name: null })
    })
    open('One\n\nTwo\n', { importFile })
    editor.commands.setTextSelection(2)
    paste([file('image.png')])
    await vi.waitFor(() => expect(release).toBeTypeOf('function'))
    editor.commands.insertContentAt(1, 'Zero ')
    release()
    await vi.waitFor(() => expect(body()).toBe('Zero One\n\n![[000000000000.png]]\n\nTwo\n'))
  })

  it('refuses a file over the limit without reading it', async () => {
    const importFile = vi.fn()
    const onError = open('One\n', { importFile })
    const big = file('huge.mov')
    Object.defineProperty(big, 'size', { value: MAX_FILE_BYTES + 1 })
    paste([big])
    await vi.waitFor(() => expect(onError).toHaveBeenCalled())
    expect(onError.mock.calls[0][0].message).toContain('huge.mov is over 100 MB')
    expect(importFile).not.toHaveBeenCalled()
  })

  it('shows a failed import and leaves the note as it was', async () => {
    const failure = { code: 'TOO_LARGE', message: 'Too big.' }
    const onError = open('One\n', { importFile: async () => Promise.reject(failure) })
    paste([file('a.png')])
    await vi.waitFor(() => expect(onError).toHaveBeenCalledWith(failure))
    expect(body()).toBe('One\n')
  })

  it('says so when the note cannot take files yet', async () => {
    const onError = open('One\n')
    paste([file('a.png')])
    await vi.waitFor(() => expect(onError).toHaveBeenCalled())
    expect(onError.mock.calls[0][0].message).toContain('can’t take files right now')
  })

  it('leaves pasted text to the editor', () => {
    const importFile = vi.fn()
    open('One\n', { importFile })
    paste([])
    expect(importFile).not.toHaveBeenCalled()
  })
})
