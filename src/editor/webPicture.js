import { isLocalAddress, pictureLabel, webAddress } from './webImages.js'

const LOCAL = 'It’s on a local network, so it isn’t loaded.'
const OFFLINE = 'You’re offline.'
const FAILED = 'It couldn’t be loaded.'
const INSECURE = 'Its website may not offer a secure connection.'

// One web image as a picture: a held space while it loads, the image, or why it isn't shown
// with Try again. The request carries no referrer; the page's own headers keep cookies out
// where the browser supports it (the server's shell.rs), and an `<img>` never runs scripts.
// - `onSettled(isFailed)`: it loaded, or didn't.
export class WebPicture {
  #image
  #onSettled
  #img = null

  constructor(image, onSettled) {
    this.#image = image
    this.#onSettled = onSettled
    this.dom = document.createElement('div')
    // Takes the focus while its Try again is gone.
    this.dom.tabIndex = -1
    this.#load()
  }

  // Stops a load under way.
  destroy() {
    this.#img?.removeAttribute('src')
    this.#img = null
  }

  #load() {
    const url = webAddress(this.#image.address)
    if (isLocalAddress(url)) {
      // Told once the editor has taken the picture in.
      queueMicrotask(() => this.#fail(LOCAL, false))
      this.#show('loading')
      return
    }
    const insecure = url.protocol === 'http:'
    // The page allows secure addresses only, and browsers would upgrade it on their own.
    if (insecure) url.protocol = 'https:'
    const img = document.createElement('img')
    this.#img = img
    img.referrerPolicy = 'no-referrer'
    img.loading = 'lazy'
    img.decoding = 'async'
    img.draggable = false
    img.alt = ''
    img.addEventListener('load', () => this.#img === img && this.#loaded())
    img.addEventListener('error', () => {
      if (this.#img !== img) return
      if (navigator.onLine === false) this.#fail(OFFLINE)
      else this.#fail(insecure ? INSECURE : FAILED)
    })
    img.src = url.href
    this.#show('loading', img, text('span', 'web-picture-note', `Loading ${this.#label}…`))
  }

  get #label() {
    return pictureLabel(this.#image)
  }

  #loaded() {
    this.#keepPlace(() => {
      this.#img.alt = this.#label
      this.#show('loaded', this.#img)
    })
    this.#onSettled(false)
  }

  #fail(problem, canRetry = true) {
    const hadFocus = document.activeElement === this.dom
    const words = document.createElement('div')
    words.append(
      text('div', 'web-picture-name', this.#label),
      text('div', 'web-picture-problem', problem),
    )
    const parts = [words]
    if (canRetry) {
      const retry = text('button', 'web-picture-retry', 'Try again')
      retry.type = 'button'
      retry.setAttribute('aria-label', `Try again to load ${this.#label}`)
      retry.addEventListener('click', () => {
        this.#load()
        this.dom.focus({ preventScroll: true })
      })
      parts.push(retry)
      if (hadFocus) queueMicrotask(() => retry.focus({ preventScroll: true }))
    }
    this.#keepPlace(() => this.#show('failed', ...parts))
    this.#onSettled(true)
  }

  // Runs `resize`; browsers that don't keep the reader's place when something above it
  // changes height (Safari) are scrolled by the difference.
  #keepPlace(resize) {
    const before = this.dom.getBoundingClientRect()
    resize()
    if (globalThis.CSS?.supports?.('overflow-anchor', 'auto') || before.bottom >= 0) return
    window.scrollBy(0, this.dom.getBoundingClientRect().height - before.height)
  }

  #show(state, ...parts) {
    this.dom.className = `web-picture is-${state}`
    this.dom.setAttribute('aria-busy', String(state === 'loading'))
    this.dom.replaceChildren(...parts)
  }
}

function text(tag, className, words) {
  const node = document.createElement(tag)
  node.className = className
  node.textContent = words
  return node
}
