import { Extension } from '@tiptap/core'
import { Plugin } from '@tiptap/pm/state'
import { embedKind, embedName, formatSize } from '../embeds.js'
import { openImageViewer } from '../imageViewer.js'
import { openPdfViewer } from '../pdfViewer.js'
import { renderFirstPage } from '../pdfPreview.js'

// Widest preview, in CSS pixels: the note column.
const MAX_PREVIEW_PX = 720

// `![[file]]` blocks shown as the file: an image, a PDF's first page, or a card with an
// Open button (docs/03 §4). The Markdown stays `![[<id>.<ext>|Name]]`.
// - `describe(src)`: resolves to `{ url, size }`, or rejects with `{ code: 'NOT_FOUND' }`
//   or `{ problem }`, the words the card shows.
// - `open(src)`: hands the file to the system's default app.
export const EmbedView = Extension.create({
  name: 'embedView',

  addOptions() {
    return { describe: async () => null, open: async () => {} }
  },

  addProseMirrorPlugins() {
    const options = this.options
    return [
      new Plugin({
        props: { nodeViews: { fileEmbed: (node) => new EmbedNodeView(node, options) } },
      }),
    ]
  },
})

class EmbedNodeView {
  constructor(node, { describe, open }) {
    this.node = node
    this.open = open
    this.dom = element('div', { class: 'file-embed', 'data-kind': embedKind(node.attrs.src) })
    this.dom.contentEditable = 'false'
    this.show(this.placeholder())
    describe(node.attrs.src).then(
      (info) => !this.destroyed && this.showFile(info),
      (error) => !this.destroyed && this.show(this.card(null, cardProblem(error))),
    )
  }

  // Images and PDFs hold their space while loading; a file shows its card at once.
  placeholder() {
    if (embedKind(this.node.attrs.src) === 'file') return this.card(null)
    return element('div', { class: 'embed-loading', 'aria-label': 'Loading file' })
  }

  showFile(info) {
    const kind = embedKind(this.node.attrs.src)
    if (kind === 'image') this.showImage(info)
    else if (kind === 'pdf') this.showPdf(info)
    else this.show(this.card(info))
  }

  showImage(info) {
    const image = element('img', {
      src: info.url,
      alt: this.node.attrs.name ?? '',
      loading: 'lazy',
      decoding: 'async',
      draggable: 'false',
      // Its shape, so the space is held before it loads.
      ...(info.media && {
        width: Math.round(info.media.width),
        height: Math.round(info.media.height),
      }),
    })
    // Fades in once decoded; a file that is not a readable image becomes a card.
    image.addEventListener('load', () => image.classList.add('is-loaded'), { once: true })
    image.addEventListener('error', () => this.show(this.card(info, 'Couldn’t show this image.')))
    // A click shows it full screen.
    const name = embedName(this.node.attrs)
    const view = element('button', { type: 'button', class: 'embed-view embed-image' }, [image])
    view.setAttribute('aria-label', `View ${name} full screen`)
    view.addEventListener('click', () => openImageViewer(info.url, name))
    this.show(view)
  }

  showPdf(info) {
    const name = embedName(this.node.attrs)
    // The button names it; the page is its picture.
    const canvas = element('canvas', { 'aria-hidden': 'true' })
    // A click on the page reads every page.
    const view = element('button', { type: 'button', class: 'embed-view' }, [canvas])
    view.setAttribute('aria-label', `Read ${name}`)
    view.addEventListener('click', () => openPdfViewer(info.url, name))
    const frame = element('div', { class: 'embed-pdf' }, [view, this.caption(info)])
    const width = Math.min(this.dom.clientWidth || MAX_PREVIEW_PX, MAX_PREVIEW_PX)
    // The frame shows as soon as the page's shape is known, from the vault or else from
    // pdf.js, and the page draws into it.
    if (info.media) {
      canvas.style.width = `${width}px`
      canvas.style.aspectRatio = `${info.media.width} / ${info.media.height}`
      this.show(frame)
    }
    const sized = () => {
      if (this.destroyed) return
      // The canvas now has pdf.js's own shape, which wins over the vault's guess.
      canvas.style.aspectRatio = ''
      if (!info.media) this.show(frame)
    }
    renderFirstPage(info.url, canvas, width, sized).then(
      () => !this.destroyed && canvas.classList.add('is-loaded'),
      () => !this.destroyed && this.show(this.card(info, 'Couldn’t show this PDF.')),
    )
  }

  // Name and size under a preview, with Open.
  caption(info) {
    return element('div', { class: 'embed-caption' }, [
      element('span', { class: 'embed-name' }, [embedName(this.node.attrs)]),
      element('span', { class: 'embed-size' }, [sizeText(info)]),
      this.openButton(),
    ])
  }

  // - `info`: null while loading or when the file is unreadable.
  // - `problem`: why the file is not shown, if it is not.
  card(info, problem) {
    const details = problem ?? (info ? sizeText(info) : ' ')
    return element('div', { class: 'embed-card' }, [
      element('span', { class: 'embed-icon', 'aria-hidden': 'true' }),
      element('span', { class: 'embed-text' }, [
        element('span', { class: 'embed-name' }, [embedName(this.node.attrs)]),
        element('span', { class: problem ? 'embed-problem' : 'embed-size' }, [details]),
      ]),
      ...(info ? [this.openButton()] : []),
    ])
  }

  openButton() {
    const button = element('button', { type: 'button', class: 'embed-open' }, ['Open'])
    button.setAttribute('aria-label', `Open ${embedName(this.node.attrs)}`)
    button.addEventListener('click', () => this.open(this.node.attrs.src))
    return button
  }

  show(content) {
    this.dom.replaceChildren(content)
  }

  update(node) {
    if (node.type !== this.node.type || node.attrs.src !== this.node.attrs.src) return false
    this.node = node
    return true
  }

  // The Open button works like a button, not like a click that selects the block.
  stopEvent(event) {
    return event.target instanceof Element && event.target.closest('button') !== null
  }

  ignoreMutation() {
    return true
  }

  destroy() {
    this.destroyed = true
  }
}

// A size the host didn't learn (null) shows as nothing.
const sizeText = (info) => (info.size == null ? ' ' : formatSize(info.size))

// `error.problem`, when `describe` gives one, says it in the host's own words.
function cardProblem(error) {
  if (error?.problem) return error.problem
  return error?.code === 'NOT_FOUND'
    ? 'This file is missing from the vault.'
    : 'Couldn’t read this file.'
}

function element(tag, attributes = {}, children = []) {
  const node = document.createElement(tag)
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value)
  node.append(...children)
  return node
}
