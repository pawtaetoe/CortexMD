// Longest close fade, in ms; matches the viewers' transitions in styles.css.
const FADE_MS = 150

// Shows `children` full screen in a modal dialog with class `className` over a dimmed page.
// Esc closes it, and focus returns to what opened it. Returns `{ viewer, close }`.
// - `onClose()`: runs once as it starts to close, to stop work for it.
export function openModalViewer(className, label, children, { onClose = () => {} } = {}) {
  const viewer = document.createElement('dialog')
  viewer.className = className
  viewer.setAttribute('aria-label', label)
  viewer.append(...children)

  let closing = false
  const close = () => {
    if (closing) return
    closing = true
    onClose()
    viewer.classList.remove('is-shown')
    const done = () => {
      if (!viewer.isConnected) return
      viewer.close()
      viewer.remove()
    }
    // Waits for the fade, with a timer in case it never runs (reduced motion turns it off);
    // other transitions inside, like a button's hover, do not end it.
    viewer.addEventListener('transitionend', (event) => event.propertyName === 'opacity' && done())
    setTimeout(done, FADE_MS)
  }
  viewer.addEventListener('cancel', (event) => {
    event.preventDefault()
    close()
  })

  document.body.append(viewer)
  viewer.showModal()
  // Shown on the next frame, so the fade starts from the closed look.
  requestAnimationFrame(() => viewer.classList.add('is-shown'))
  return { viewer, close }
}
