import { isLocalAddress, pictureLabel, webAddress } from './webImages.js'

const LOCAL = 'It’s on a local network, so it isn’t loaded.'
const OFFLINE = 'You’re offline.'
const FAILED = 'It couldn’t be loaded.'
const INSECURE = 'Its website may not offer a secure connection.'

// The server's document for one picture (public/picture.rs). The page's own policy keeps it
// from other websites; this document's allows https images and nothing else.
const FRAME = '/s/_assets/picture'
// How long a loaded frame may take to say it is loading the image; one that couldn't be
// fetched never does.
const ANSWER_MS = 5000
const MAX_SIDE_PX = 100_000

const isSide = (side) => Number.isInteger(side) && side > 0 && side <= MAX_SIDE_PX

// One web image as a picture: a held space while it loads, the image, or why it isn't shown
// with Try again. The image is in a sandboxed frame, so its website learns nothing of the
// page: no address, referrer or, where the browser supports it, cookies.
// - `onSettled(isFailed)`: it loaded, or didn't.
export class WebPicture {
  #image
  #onSettled
  #frame = null
  #port = null
  #timer = null

  constructor(image, onSettled) {
    this.#image = image
    this.#onSettled = onSettled
    this.dom = document.createElement('div')
    // Takes the focus while its Try again is gone.
    this.dom.tabIndex = -1
    this.#load()
  }

  // Takes the image's new alt text; the address stays.
  rename(image) {
    this.#image = image
    this.#writeLabel()
  }

  // Stops a load under way.
  destroy() {
    this.#hangUp()
    this.#frame?.remove()
    this.#frame = null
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
    // The frame allows secure addresses only, and browsers would upgrade it on their own.
    if (insecure) url.protocol = 'https:'
    const frame = document.createElement('iframe')
    this.#frame = frame
    frame.setAttribute('sandbox', 'allow-scripts')
    frame.referrerPolicy = 'no-referrer'
    frame.loading = 'lazy'
    // The picture around it is what is read out and focused.
    frame.tabIndex = -1
    frame.setAttribute('aria-hidden', 'true')
    // A frame moved in the page loads again, and is asked again.
    frame.addEventListener('load', () => {
      if (this.#frame === frame) this.#ask(url.href, insecure ? INSECURE : FAILED)
    })
    frame.src = FRAME
    this.#show('loading', frame, element('span', 'web-picture-note'))
  }

  // Sends the frame its address, with a port only it can answer on.
  #ask(address, problem) {
    this.#hangUp()
    const { port1, port2 } = new MessageChannel()
    this.#port = port1
    const failed = () => this.#fail(navigator.onLine === false ? OFFLINE : problem)
    port1.onmessage = ({ data }) => {
      if (this.#port !== port1) return
      clearTimeout(this.#timer)
      if (data?.state === 'loading') return
      const { state, width, height } = data ?? {}
      if (state === 'loaded' && isSide(width) && isSide(height)) this.#loaded(width, height)
      else failed()
    }
    if (navigator.onLine === false) {
      failed()
      return
    }
    this.#timer = setTimeout(failed, ANSWER_MS)
    // A sandboxed frame has no origin to name.
    this.#frame.contentWindow.postMessage({ address }, '*', [port2])
  }

  #hangUp() {
    clearTimeout(this.#timer)
    this.#port?.close()
    this.#port = null
  }

  get #label() {
    return pictureLabel(this.#image)
  }

  #loaded(width, height) {
    this.#hangUp()
    this.#keepPlace(() => {
      this.#frame.width = width
      this.#frame.height = height
      this.#frame.style.aspectRatio = `${width} / ${height}`
      this.#show('loaded', this.#frame)
    })
    this.#onSettled(false)
  }

  #fail(problem, canRetry = true) {
    this.#hangUp()
    this.#frame = null
    const hadFocus = document.activeElement === this.dom
    const words = element('div')
    const why = element('div', 'web-picture-problem')
    why.textContent = problem
    words.append(element('div', 'web-picture-name'), why)
    const parts = [words]
    if (canRetry) {
      const retry = element('button', 'web-picture-retry')
      retry.type = 'button'
      retry.textContent = 'Try again'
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

  // Parts already there aren't touched, as a frame put back would load again.
  #show(state, ...parts) {
    this.dom.className = `web-picture is-${state}`
    this.dom.setAttribute('aria-busy', String(state === 'loading'))
    for (const child of [...this.dom.childNodes]) if (!parts.includes(child)) child.remove()
    this.dom.append(...parts.filter((part) => part.parentNode !== this.dom))
    this.#writeLabel()
  }

  // Writes what the picture is called wherever its state says it.
  #writeLabel() {
    const label = this.#label
    const write = (className, set) => {
      const part = this.dom.querySelector(`.${className}`)
      if (part) set(part)
    }
    write('web-picture-note', (note) => (note.textContent = `Loading ${label}…`))
    write('web-picture-name', (name) => (name.textContent = label))
    write('web-picture-retry', (retry) =>
      retry.setAttribute('aria-label', `Try again to load ${label}`),
    )
    if (this.dom.classList.contains('is-loaded')) {
      this.dom.setAttribute('role', 'img')
      this.dom.setAttribute('aria-label', label)
    } else {
      this.dom.removeAttribute('role')
      this.dom.removeAttribute('aria-label')
    }
  }
}

function element(tag, className = '') {
  const node = document.createElement(tag)
  node.className = className
  return node
}
