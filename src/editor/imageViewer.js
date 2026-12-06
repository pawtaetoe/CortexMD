// Longest close fade, in ms; matches `.image-viewer` in styles.css.
const FADE_MS = 200

// Shows an image full screen (docs/03 §4) in a modal dialog over a dimmed page. A click
// anywhere or Esc closes it, and focus returns to what opened it.
export function openImageViewer(url, name) {
  const image = document.createElement('img')
  image.src = url
  image.alt = name
  image.draggable = false
  const viewer = document.createElement('dialog')
  viewer.className = 'image-viewer'
  viewer.setAttribute('aria-label', name)
  viewer.append(image)

  let closing = false
  const close = () => {
    if (closing) return
    closing = true
    viewer.classList.remove('is-shown')
    const done = () => {
      if (!viewer.isConnected) return
      viewer.close()
      viewer.remove()
    }
    // Waits for the fade, with a timer in case it never runs (reduced motion turns it off).
    viewer.addEventListener('transitionend', done, { once: true })
    setTimeout(done, FADE_MS)
  }
  viewer.addEventListener('cancel', (event) => {
    event.preventDefault()
    close()
  })
  viewer.addEventListener('click', close)

  document.body.append(viewer)
  viewer.showModal()
  // Shown on the next frame, so the fade and zoom start from the closed look.
  requestAnimationFrame(() => viewer.classList.add('is-shown'))
  return viewer
}
