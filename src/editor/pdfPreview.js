// Starts loading the PDF at `url`; resolves to pdf.js's loading task, whose `promise` gives
// the document and whose `destroy()` frees the worker's copy (docs/03 §4).
// pdf.js loads on first use; eval and the PDF's own scripts stay off.
export async function openPdf(url) {
  const [pdfjs, worker] = await Promise.all([
    import('pdfjs-dist'),
    import('pdfjs-dist/build/pdf.worker.min.mjs?url'),
  ])
  // The query passes by copies browsers cached before assets had the header a worker needs.
  pdfjs.GlobalWorkerOptions.workerSrc = `${worker.default}?embedder`
  return pdfjs.getDocument({ url, isEvalSupported: false, enableXfa: false })
}

// Sizes `canvas` for `page` drawn `width` CSS pixels wide, sharp on high-density screens;
// returns the viewport to draw it with.
export function fitPage(page, canvas, width) {
  const scale = width / page.getViewport({ scale: 1 }).width
  const viewport = page.getViewport({ scale: scale * (window.devicePixelRatio || 1) })
  canvas.width = Math.floor(viewport.width)
  canvas.height = Math.floor(viewport.height)
  canvas.style.width = `${width}px`
  return viewport
}

// Draws page 1 of the PDF at `url` into `canvas`, `width` CSS pixels wide.
// `onSized()` runs once the canvas has the page's shape, before the slower drawing.
export async function renderFirstPage(url, canvas, width, onSized = () => {}) {
  const loading = await openPdf(url)
  try {
    const page = await (await loading.promise).getPage(1)
    const viewport = fitPage(page, canvas, width)
    onSized()
    await page.render({ canvas, canvasContext: canvas.getContext('2d'), viewport }).promise
  } finally {
    // Only page 1 is kept, as pixels.
    await loading.destroy()
  }
}
