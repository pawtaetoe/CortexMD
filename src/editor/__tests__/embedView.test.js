// @vitest-environment jsdom
import { Editor } from '@tiptap/core'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { embedKind, formatSize } from '../embeds.js'
import { EmbedView } from '../extensions/embedView.js'
import { createExtensions } from '../extensions/index.js'
import { MarkdownCodec } from '../markdownCodec.js'

// Sizes the canvas at once, as pdf.js does before drawing.
const drawAtOnce = async (url, canvas, width, onSized) => onSized()
const renderFirstPage = vi.fn(drawAtOnce)
vi.mock('../pdfPreview.js', () => ({
  renderFirstPage: (...args) => renderFirstPage(...args),
}))

const openPdfViewer = vi.fn()
vi.mock('../pdfViewer.js', () => ({
  openPdfViewer: (...args) => openPdfViewer(...args),
}))

const codec = new MarkdownCodec()
let editor

afterEach(() => {
  editor?.destroy()
  renderFirstPage.mockReset().mockImplementation(drawAtOnce)
})

const INFO = { url: 'asset://localhost/vault/.attachments/file', size: 2_516_582 }

function open(markdownText, { describe = async () => INFO, onOpen = vi.fn() } = {}) {
  editor = new Editor({
    element: document.body.appendChild(document.createElement('div')),
    extensions: [...createExtensions(), EmbedView.configure({ describe, open: onOpen })],
    content: codec.parse(markdownText),
  })
  return onOpen
}

const embed = () => editor.view.dom.querySelector('.file-embed')

describe('embedKind', () => {
  it('shows images, PDFs, and a card for anything else', () => {
    expect(embedKind('a.png')).toBe('image')
    expect(embedKind('a.SVG')).toBe('image')
    expect(embedKind('a.pdf')).toBe('pdf')
    expect(embedKind('a.docx')).toBe('file')
    expect(embedKind('noextension')).toBe('file')
  })
})

describe('formatSize', () => {
  it('reads like a file manager', () => {
    expect(formatSize(1023)).toBe('1023 B')
    expect(formatSize(1024)).toBe('1.0 KB')
    expect(formatSize(2_516_582)).toBe('2.4 MB')
    expect(formatSize(50 * 1024 * 1024)).toBe('50 MB')
  })
})

describe('EmbedView', () => {
  it('shows an image, with its name as the description', async () => {
    open('![[0123456789ab.png|Diagram.png]]\n')
    await vi.waitFor(() => expect(embed().querySelector('img')).not.toBeNull())
    const image = embed().querySelector('img')
    expect(image.getAttribute('src')).toBe(INFO.url)
    expect(image.getAttribute('alt')).toBe('Diagram.png')
  })

  it('shows an image full screen on click, and closes on the next click', async () => {
    // jsdom has dialogs but no modal ones.
    HTMLDialogElement.prototype.showModal ??= function () {
      this.open = true
    }
    HTMLDialogElement.prototype.close ??= function () {
      this.open = false
    }
    vi.useFakeTimers({ toFake: ['setTimeout', 'requestAnimationFrame'] })
    open('![[0123456789ab.png|Diagram.png]]\n')
    await vi.waitFor(() => expect(embed().querySelector('.embed-image')).not.toBeNull())
    const button = embed().querySelector('.embed-image')
    expect(button.getAttribute('aria-label')).toBe('View Diagram.png full screen')

    button.click()
    const viewer = document.querySelector('dialog.image-viewer')
    expect(viewer.open).toBe(true)
    expect(viewer.querySelector('img').getAttribute('src')).toBe(INFO.url)
    vi.advanceTimersToNextFrame()
    expect(viewer.classList.contains('is-shown')).toBe(true)

    viewer.click()
    expect(viewer.classList.contains('is-shown')).toBe(false)
    vi.advanceTimersByTime(200)
    expect(document.querySelector('dialog.image-viewer')).toBeNull()
    vi.useRealTimers()
  })

  it('turns an image that fails to load into a card', async () => {
    open('![[0123456789ab.png]]\n')
    await vi.waitFor(() => expect(embed().querySelector('img')).not.toBeNull())
    embed().querySelector('img').dispatchEvent(new Event('error'))
    expect(embed().textContent).toContain('Couldn’t show this image.')
  })

  it('shows a card with name, size and Open for other files', async () => {
    const onOpen = open('![[0123456789ab.docx|Report.docx]]\n')
    await vi.waitFor(() => expect(embed().textContent).toContain('2.4 MB'))
    expect(embed().textContent).toContain('Report.docx')
    embed().querySelector('button').click()
    expect(onOpen).toHaveBeenCalledWith('0123456789ab.docx')
  })

  it('draws a PDF’s first page with a caption', async () => {
    open('![[0123456789ab.pdf|Board.pdf]]\n')
    await vi.waitFor(() => expect(embed().querySelector('.embed-pdf')).not.toBeNull())
    expect(renderFirstPage).toHaveBeenCalledWith(
      INFO.url,
      expect.any(HTMLCanvasElement),
      720,
      expect.any(Function),
    )
    expect(embed().textContent).toContain('Board.pdf')
  })

  it('holds an image’s shape before it loads', async () => {
    const describe = async () => ({ ...INFO, media: { width: 1200.4, height: 700 } })
    open('![[0123456789ab.png|Diagram.png]]\n', { describe })
    await vi.waitFor(() => expect(embed().querySelector('img')).not.toBeNull())
    const image = embed().querySelector('img')
    expect([image.getAttribute('width'), image.getAttribute('height')]).toEqual(['1200', '700'])
  })

  it('shows a PDF’s frame at the page’s shape while the page draws', async () => {
    let sized, drawn
    renderFirstPage.mockImplementation((url, canvas, width, onSized) => {
      sized = onSized
      return new Promise((resolve) => (drawn = resolve))
    })
    const describe = async () => ({ ...INFO, media: { width: 595, height: 842 } })
    open('![[0123456789ab.pdf|Board.pdf]]\n', { describe })
    await vi.waitFor(() => expect(embed().querySelector('.embed-pdf')).not.toBeNull())
    const canvas = embed().querySelector('canvas')
    expect(canvas.style.aspectRatio).toBe('595 / 842')
    expect(canvas.style.width).toBe('720px')
    expect(canvas.classList.contains('is-loaded')).toBe(false)

    // Once pdf.js has sized the canvas, its shape wins over the vault's guess.
    sized()
    expect(canvas.style.aspectRatio).toBe('')
    drawn()
    await vi.waitFor(() => expect(canvas.classList.contains('is-loaded')).toBe(true))
    expect(embed().querySelector('canvas')).toBe(canvas)
  })

  it('shows a PDF’s frame once pdf.js knows the page’s shape, before it draws', async () => {
    let sized
    renderFirstPage.mockImplementation((url, canvas, width, onSized) => {
      sized = onSized
      return new Promise(() => {})
    })
    open('![[0123456789ab.pdf|Big.pdf]]\n')
    await vi.waitFor(() => expect(sized).toBeDefined())
    expect(embed().querySelector('.embed-pdf')).toBeNull()
    sized()
    expect(embed().querySelector('.embed-pdf')).not.toBeNull()
  })

  it('opens every page of a PDF from its first page', async () => {
    open('![[0123456789ab.pdf|Board.pdf]]\n')
    await vi.waitFor(() => expect(embed().querySelector('.embed-pdf')).not.toBeNull())
    const button = embed().querySelector('.embed-view')
    expect(button.getAttribute('aria-label')).toBe('Read Board.pdf')
    button.click()
    expect(openPdfViewer).toHaveBeenCalledWith(INFO.url, 'Board.pdf')
  })

  it('falls back to a card when a PDF cannot be drawn', async () => {
    renderFirstPage.mockRejectedValue(new Error('bad pdf'))
    open('![[0123456789ab.pdf]]\n')
    await vi.waitFor(() => expect(embed().textContent).toContain('Couldn’t show this PDF.'))
    expect(embed().querySelector('button')).not.toBeNull()
  })

  it('says when the file is missing, with nothing to open', async () => {
    const describe = async () => Promise.reject({ code: 'NOT_FOUND', message: 'gone' })
    open('![[0123456789ab.png|Gone.png]]\n', { describe })
    await vi.waitFor(() =>
      expect(embed().textContent).toContain('This file is missing from the vault.'),
    )
    expect(embed().querySelector('button')).toBeNull()
  })

  it('keeps the Markdown as written', () => {
    open('![[0123456789ab.pdf|Board.pdf]]\n')
    expect(codec.serialize(editor.getJSON())).toBe('![[0123456789ab.pdf|Board.pdf]]\n')
  })
})
