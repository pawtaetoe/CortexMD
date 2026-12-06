// Draws page 1 of the PDF at `url` into `canvas`, `width` CSS pixels wide (docs/03 §4).
// `onSized()` runs once the canvas has the page's shape, before the slower drawing.
// pdf.js loads on first use; eval and the PDF's own scripts stay off.
export async function renderFirstPage(url, canvas, width, onSized = () => {}) {
  const [pdfjs, worker] = await Promise.all([
    import('pdfjs-dist'),
    import('pdfjs-dist/build/pdf.worker.min.mjs?url'),
  ])
  pdfjs.GlobalWorkerOptions.workerSrc = worker.default
  const loading = pdfjs.getDocument({ url, isEvalSupported: false, enableXfa: false })
  try {
    const pdf = await loading.promise
    const page = await pdf.getPage(1)
    const scale = width / page.getViewport({ scale: 1 }).width
    // Sharp on high-density screens.
    const viewport = page.getViewport({ scale: scale * (window.devicePixelRatio || 1) })
    canvas.width = Math.floor(viewport.width)
    canvas.height = Math.floor(viewport.height)
    canvas.style.width = `${width}px`
    onSized()
    await page.render({ canvas, canvasContext: canvas.getContext('2d'), viewport }).promise
  } finally {
    // Frees the worker's copy of the file; only page 1 is kept, as pixels.
    await loading.destroy()
  }
}
