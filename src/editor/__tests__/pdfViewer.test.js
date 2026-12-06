// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { openPdfViewer } from '../pdfViewer.js'

// A document of `numPages` pages, page 1 portrait A4 and the rest landscape.
function fakeDocument(numPages) {
  const renders = []
  // pdf.js hands out one page object per page number.
  const pages = new Map()
  const cached = (number) => {
    if (!pages.has(number)) pages.set(number, page(number))
    return pages.get(number)
  }
  const page = (number) => ({
    cleanup: vi.fn(),
    getViewport: ({ scale }) =>
      number === 1
        ? { width: 595 * scale, height: 842 * scale }
        : { width: 842 * scale, height: 595 * scale },
    render: () => {
      const task = { number, cancel: vi.fn() }
      task.promise = new Promise((resolve, reject) => {
        task.finish = resolve
        task.cancel.mockImplementation(() => reject(new Error('cancelled')))
      })
      renders.push(task)
      return task
    },
  })
  const task = {
    promise: Promise.resolve({ numPages, getPage: async (number) => cached(number) }),
    destroy: vi.fn(),
  }
  return { task, renders, pages }
}

let documentUnderTest
const openPdf = vi.fn(async () => documentUnderTest.task)
vi.mock('../pdfPreview.js', async (original) => ({
  ...(await original()),
  openPdf: (...args) => openPdf(...args),
}))

// Stands in for the browser's observer: `reach(canvas, near)` says a page came near or left.
let observed
class FakeObserver {
  constructor(callback) {
    observed = { callback, targets: [], disconnect: vi.fn() }
    this.disconnect = observed.disconnect
  }
  observe(target) {
    observed.targets.push(target)
  }
}
const reach = (target, isIntersecting) => observed.callback([{ target, isIntersecting }])

beforeEach(() => {
  vi.stubGlobal('IntersectionObserver', FakeObserver)
  HTMLDialogElement.prototype.showModal ??= function () {
    this.open = true
  }
  HTMLDialogElement.prototype.close ??= function () {
    this.open = false
  }
})

afterEach(() => {
  vi.unstubAllGlobals()
  document.body.replaceChildren()
  observed = null
})

const pageCanvases = () => [...document.querySelectorAll('.pdf-pages canvas')]

describe('openPdfViewer', () => {
  it('holds every page’s space at once and draws only pages near the view', async () => {
    documentUnderTest = fakeDocument(3)
    openPdfViewer('asset://board.pdf', 'Board.pdf')
    expect(document.querySelector('.pdf-viewer').getAttribute('aria-label')).toBe('Board.pdf')
    await vi.waitFor(() => expect(pageCanvases()).toHaveLength(3))
    const [first, second, third] = pageCanvases()
    expect(third.style.aspectRatio).toBe('595 / 842')
    expect(third.getAttribute('aria-label')).toBe('Page 3 of 3')
    expect(observed.targets).toEqual([first, second, third])

    reach(second, true)
    await vi.waitFor(() => expect(documentUnderTest.renders).toHaveLength(1))
    // Drawn at its own, landscape, shape.
    expect(second.style.aspectRatio).toBe('')
    expect(second.width).toBeGreaterThan(second.height)
    documentUnderTest.renders[0].finish()
    await vi.waitFor(() => expect(second.classList.contains('is-loaded')).toBe(true))
    expect(first.classList.contains('is-loaded')).toBe(false)
  })

  it('gives a page’s pixels back once it is far from view, keeping its shape', async () => {
    documentUnderTest = fakeDocument(2)
    openPdfViewer('asset://board.pdf', 'Board.pdf')
    await vi.waitFor(() => expect(pageCanvases()).toHaveLength(2))
    const second = pageCanvases()[1]
    reach(second, true)
    await vi.waitFor(() => expect(documentUnderTest.renders).toHaveLength(1))
    const { width, height } = second
    reach(second, false)
    expect(documentUnderTest.renders[0].cancel).toHaveBeenCalled()
    expect([second.width, second.height]).toEqual([0, 0])
    expect(second.style.aspectRatio).toBe(`${width} / ${height}`)
    // pdf.js's own copy of the page goes too.
    expect(documentUnderTest.pages.get(2).cleanup).toHaveBeenCalled()

    // Coming back draws it again.
    reach(second, true)
    await vi.waitFor(() => expect(documentUnderTest.renders).toHaveLength(2))
  })

  it('draws a page once when it leaves and comes back before it was fetched', async () => {
    documentUnderTest = fakeDocument(2)
    openPdfViewer('asset://board.pdf', 'Board.pdf')
    await vi.waitFor(() => expect(pageCanvases()).toHaveLength(2))
    const second = pageCanvases()[1]
    // In and out and in again, all before pdf.js answers for the page.
    reach(second, true)
    reach(second, false)
    reach(second, true)
    await vi.waitFor(() => expect(documentUnderTest.renders).toHaveLength(1))
    await new Promise((resolve) => setTimeout(resolve, 10))
    expect(documentUnderTest.renders).toHaveLength(1)
  })

  it('closes on a click beside the pages, but not on a drag ending there', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout'] })
    try {
      documentUnderTest = fakeDocument(1)
      openPdfViewer('asset://board.pdf', 'Board.pdf')
      const pages = document.querySelector('.pdf-pages')
      await vi.waitFor(() => expect(pageCanvases()).toHaveLength(1))
      pageCanvases()[0].dispatchEvent(new Event('pointerdown', { bubbles: true }))
      pages.click()
      vi.advanceTimersByTime(200)
      expect(document.querySelector('.pdf-viewer')).not.toBeNull()

      pages.dispatchEvent(new Event('pointerdown', { bubbles: true }))
      pages.click()
      vi.advanceTimersByTime(200)
      expect(document.querySelector('.pdf-viewer')).toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })

  it('stops loading and drawing when closed', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout'] })
    try {
      documentUnderTest = fakeDocument(2)
      openPdfViewer('asset://board.pdf', 'Board.pdf')
      await vi.waitFor(() => expect(pageCanvases()).toHaveLength(2))
      reach(pageCanvases()[0], true)
      await vi.waitFor(() => expect(documentUnderTest.renders).toHaveLength(1))
      document.querySelector('.pdf-viewer-close').click()
      expect(observed.disconnect).toHaveBeenCalled()
      expect(documentUnderTest.renders[0].cancel).toHaveBeenCalled()
      expect(documentUnderTest.task.destroy).toHaveBeenCalled()
      vi.advanceTimersByTime(200)
      expect(document.querySelector('.pdf-viewer')).toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })

  it('says when the PDF cannot be opened', async () => {
    documentUnderTest = { task: { promise: Promise.reject(new Error('bad')), destroy: vi.fn() } }
    documentUnderTest.task.promise.catch(() => {})
    openPdfViewer('asset://broken.pdf', 'Broken.pdf')
    await vi.waitFor(() =>
      expect(document.querySelector('.pdf-viewer-status').textContent).toBe(
        'Couldn’t open this PDF.',
      ),
    )
  })
})
