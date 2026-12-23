import { Extension } from '@tiptap/core'
import { Plugin, PluginKey } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { webImagesIn } from '../webImages.js'
import { WebPicture } from '../webPicture.js'

const WEB_IMAGES_KEY = new PluginKey('webImages')

// Shows the note's web images as pictures below the block holding their source, once
// `loadWebImages` was called; until then nothing is asked of the websites they are on.
// - Only the addresses the note had at that moment are loaded, so one typed or added by
//   someone else later waits for another call.
// - The choice lives in the editor's state, so it goes when the note closes.
export const WebImageView = Extension.create({
  name: 'webImageView',

  // The pictures shown, by their widget's key. ProseMirror may draw a widget again, as it
  // does while the note closes; a picture made again would ask its website again.
  addStorage() {
    return { rows: new Map() }
  },

  onDestroy() {
    dropRows(this.storage.rows, () => true)
  },

  addProseMirrorPlugins() {
    const { rows } = this.storage
    const rowFor = (view, key, images) => {
      if (!rows.has(key)) rows.set(key, pictureRow(view, images))
      return rows.get(key).dom
    }
    const decorate = (value, doc) => decorated(value, doc, rowFor)
    return [
      new Plugin({
        key: WEB_IMAGES_KEY,
        state: {
          init: (_, { doc }) =>
            decorate({ blocks: findBlocks(doc), allowed: new Set(), failed: new Set() }, doc),
          apply(tr, value) {
            const change = tr.getMeta(WEB_IMAGES_KEY)
            if (!tr.docChanged && !change) return value
            const blocks = tr.docChanged ? findBlocks(tr.doc) : value.blocks
            return decorate({ ...value, blocks, ...change?.(value) }, tr.doc)
          },
        },
        view: () => ({
          update: ({ state }) => {
            const { shownByKey } = WEB_IMAGES_KEY.getState(state)
            dropRows(rows, (key) => !shownByKey.has(key))
            for (const [key, { pictures }] of rows) {
              const images = shownByKey.get(key)
              pictures.forEach((picture, index) => picture.rename(images[index]))
            }
          },
        }),
        props: { decorations: (state) => WEB_IMAGES_KEY.getState(state).decorations },
      }),
    ]
  },
})

// How many of the note's web images wait to be loaded, are shown, and failed to load.
export function webImageCounts(state) {
  const { blocks, allowed, failed } = WEB_IMAGES_KEY.getState(state)
  const images = blocks.flatMap((block) => block.images)
  const shown = images.filter(({ address }) => allowed.has(address))
  return {
    waiting: images.length - shown.length,
    shown: shown.length,
    failed: shown.filter(({ address }) => failed.has(address)).length,
  }
}

// Loads the web images the note has now. The document isn't touched.
export function loadWebImages(editor) {
  change(editor.view, ({ blocks }) => ({
    allowed: new Set(blocks.flatMap(({ images }) => images.map(({ address }) => address))),
  }))
}

const change = (view, update) => view.dispatch(view.state.tr.setMeta(WEB_IMAGES_KEY, update))

function setFailed(view, address, isFailed) {
  if (WEB_IMAGES_KEY.getState(view.state).failed.has(address) === isFailed) return
  change(view, ({ failed }) => {
    const next = new Set(failed)
    if (isFailed) next.add(address)
    else next.delete(address)
    return { failed: next }
  })
}

// The blocks holding web images, `{ end, images }`, `end` the place right after the block.
function findBlocks(doc) {
  const blocks = []
  const sources = []
  doc.descendants((node, pos) => {
    if (!node.isTextblock) return true
    let source = ''
    node.forEach((child) => {
      if (child.marks.some((mark) => mark.type.name === 'plainLink')) source += child.text
      // Other text between two links keeps them apart.
      else source += '\n\n'
    })
    if (source.trim()) {
      blocks.push({ end: pos + node.nodeSize })
      sources.push(source)
    }
    return false
  })
  if (blocks.length === 0) return blocks
  return webImagesIn(sources)
    .map((images, index) => ({ ...blocks[index], images }))
    .filter(({ images }) => images.length > 0)
}

// The plugin's state, `{ blocks, allowed, failed }`, with a widget for each block's pictures.
function decorated({ blocks, allowed, failed }, doc, rowFor) {
  const shownByKey = new Map()
  const widgets = []
  for (const { end, images } of blocks) {
    const shown = images.filter(({ address }) => allowed.has(address))
    if (shown.length === 0) continue
    // The same key keeps the pictures as they are while the text around them changes, their
    // alt text included.
    let key = JSON.stringify(shown.map(({ address }) => address))
    while (shownByKey.has(key)) key += '+'
    shownByKey.set(key, shown)
    widgets.push(
      Decoration.widget(end, (view) => rowFor(view, key, shown), {
        key,
        side: -1,
        ignoreSelection: true,
        stopEvent: () => true,
      }),
    )
  }
  const decorations = DecorationSet.create(doc, widgets)
  return { blocks, allowed, failed, shownByKey, decorations }
}

// Stops and forgets the rows whose key `isGone`.
function dropRows(rows, isGone) {
  for (const [key, row] of rows) {
    if (!isGone(key)) continue
    row.pictures.forEach((picture) => picture.destroy())
    rows.delete(key)
  }
}

function pictureRow(view, images) {
  const pictures = images.map(
    (image) =>
      new WebPicture(image, (isFailed) => {
        if (!view.isDestroyed) setFailed(view, image.address, isFailed)
      }),
  )
  const dom = document.createElement('div')
  dom.className = 'web-pictures'
  dom.append(...pictures.map((picture) => picture.dom))
  return { dom, pictures }
}
