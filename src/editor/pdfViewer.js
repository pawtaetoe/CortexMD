import { openModalViewer } from './modalViewer.js'
import { fitPage, openPdf } from './pdfPreview.js'

// Widest page, in CSS pixels; narrower screens draw pages at their own width.
const MAX_PAGE_PX = 900
// Pages draw this far outside the view, as a share of its height, so scrolling finds them
// ready; pages further away drop their pixels, which bounds memory on long PDFs.
const DRAW_MARGIN = '150% 0px'

// Shows every page of the PDF at `url` in a scrollable full-screen viewer (docs/03 §4).
// Pages hold their space from the start and draw as they come near the view.
// Esc, Close or a click beside the pages closes it.
export function openPdfViewer(url, name) {
  const title = element('span', { class: 'pdf-viewer-title' }, [name])
  const closeButton = element('button', { type: 'button', class: 'pdf-viewer-close' }, ['Close'])
  const status = element('p', { class: 'pdf-viewer-status', role: 'status' }, ['Opening…'])
  // Focusable, so the arrow and page keys scroll it.
  const pages = element('div', { class: 'pdf-pages', tabindex: '0' }, [status])
  pages.setAttribute('aria-label', `Pages of ${name}`)
  const bar = element('div', { class: 'pdf-viewer-bar' }, [title, closeButton])

  let closed = false
  let loading = null
  let observer = null
  // Pages drawn or drawing, each with its own draw: `{ page, task }` as they become known.
  // A draw that finds another in its place was overtaken and stops.
  const drawn = new Map()
  const { viewer, close } = openModalViewer('pdf-viewer', name, [bar, pages], {
    onClose: () => {
      closed = true
      observer?.disconnect()
      for (const draw of drawn.values()) draw.task?.cancel()
      loading?.destroy()
    },
  })
  closeButton.addEventListener('click', close)
  // A click on the dimmed space beside the pages, pressed there too: a drag from a page
  // that ends beside it is not one.
  let pressedBeside = false
  pages.addEventListener('pointerdown', (event) => {
    pressedBeside = event.target === pages
  })
  pages.addEventListener('click', (event) => pressedBeside && event.target === pages && close())
  pages.focus()

  const show = async () => {
    const task = await openPdf(url)
    if (closed) return task.destroy()
    loading = task
    const pdf = await task.promise
    const first = await pdf.getPage(1)
    if (closed) return
    // The width inside the padding, so pages draw at the size they show.
    const style = getComputedStyle(pages)
    const inner = pages.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight)
    const width = Math.min(inner > 0 ? inner : MAX_PAGE_PX, MAX_PAGE_PX)
    const { width: firstWidth, height: firstHeight } = first.getViewport({ scale: 1 })
    // Every page holds page 1's shape until it draws, as most PDFs keep one page size.
    const canvases = Array.from({ length: pdf.numPages }, (_, index) => {
      const canvas = element('canvas', { 'data-page': String(index + 1) })
      canvas.setAttribute('aria-label', `Page ${index + 1} of ${pdf.numPages}`)
      canvas.style.width = `${width}px`
      canvas.style.aspectRatio = `${firstWidth} / ${firstHeight}`
      // No pixels until it draws: a canvas starts with 300×150 of them.
      canvas.width = 0
      canvas.height = 0
      return canvas
    })
    pages.replaceChildren(...canvases)
    // Pages whose own shape is known, from having been sized once.
    const sized = new WeakSet()

    const draw = async (canvas, own) => {
      const page = await pdf.getPage(Number(canvas.dataset.page))
      own.page = page
      if (closed || drawn.get(canvas) !== own) return
      const viewport = fitPage(page, canvas, width)
      sized.add(canvas)
      canvas.style.aspectRatio = ''
      own.task = page.render({ canvas, canvasContext: canvas.getContext('2d'), viewport })
      try {
        await own.task.promise
        if (drawn.get(canvas) === own) canvas.classList.add('is-loaded')
      } catch {
        // Cancelled: scrolled away, or closed.
      }
    }
    // A page far from view keeps its shape and gives back its pixels and the parsed page
    // pdf.js holds for it (pictures, drawing steps), so memory follows the view.
    const forget = (canvas) => {
      const own = drawn.get(canvas)
      drawn.delete(canvas)
      own.task?.cancel()
      own.page?.cleanup()
      if (!sized.has(canvas)) return
      canvas.style.aspectRatio = `${canvas.width} / ${canvas.height}`
      canvas.width = 0
      canvas.height = 0
      canvas.classList.remove('is-loaded')
    }
    observer = new IntersectionObserver(
      (entries) => {
        for (const { target, isIntersecting } of entries) {
          if (isIntersecting && !drawn.has(target)) {
            const own = {}
            drawn.set(target, own)
            draw(target, own).catch(() => drawn.get(target) === own && drawn.delete(target))
          } else if (!isIntersecting && drawn.has(target)) {
            forget(target)
          }
        }
      },
      { root: pages, rootMargin: DRAW_MARGIN },
    )
    for (const canvas of canvases) observer.observe(canvas)
  }
  show().catch(() => {
    if (closed) return
    status.textContent = 'Couldn’t open this PDF.'
    pages.replaceChildren(status)
  })
  return viewer
}

function element(tag, attributes = {}, children = []) {
  const node = document.createElement(tag)
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value)
  node.append(...children)
  return node
}
