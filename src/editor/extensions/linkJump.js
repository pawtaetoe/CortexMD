import { Extension } from '@tiptap/core'
import { Plugin, PluginKey, TextSelection } from '@tiptap/pm/state'
import { Decoration, DecorationSet } from '@tiptap/pm/view'
import { plainPath } from '../../vault/sides.js'
import { spaceLinkTarget, targetPath } from '../pageLinks.js'
import { toWikilinkMarkdown } from './wikilink.js'

const LINK_FLASH_KEY = new PluginKey('linkFlash')
// How long a jumped-to block glows; the `link-flash` animation in styles.css.
export const FLASH_MS = 1600
// Line starts the editor shows as structure, not text: headings, quotes, lists, task boxes.
const BLOCK_MARKERS = /^(?:#{1,6}\s+|>\s?|[-*+]\s+|\d+[.)]\s+|\[[ xX]\]\s+)*/

// Text blocks read with their page links as Markdown, as the snippet shows them.
const leafMarkdown = (leaf) => (leaf.type.name === 'wikilink' ? toWikilinkMarkdown(leaf.attrs) : '')

// Where a jump to the first link to note `path` lands, `{ caret, block }`, else null:
// - The first page link to `path`, matched as the index does (any case, heading or alias).
// - Else the start of the first text block holding `snippet`, the link's line in Linked from.
export function linkSpot(doc, path, snippet) {
  // A space page is linked as `@<slug>/…` from outside its space.
  const wanted = [plainPath(path), spaceLinkTarget(path) && `${spaceLinkTarget(path)}.md`]
    .filter(Boolean)
    .map((each) => each.toLowerCase())
  let spot = null
  doc.descendants((node, pos) => {
    const linked = node.type.name === 'wikilink' && targetPath(node.attrs.target).toLowerCase()
    if (!spot && wanted.includes(linked)) spot = { caret: pos, block: doc.resolve(pos).before() }
    return !spot
  })
  if (spot) return spot
  const line = snippet.replace(/^…|…$/g, '').replace(BLOCK_MARKERS, '').trim()
  if (!line) return null
  doc.descendants((node, pos) => {
    if (spot || !node.isTextblock) return !spot
    if (node.textBetween(0, node.content.size, '', leafMarkdown).includes(line)) {
      spot = { caret: pos + 1, block: pos }
    }
    return false
  })
  return spot
}

// Whether a note's `focus` (see NoteEditor) is a jump to a link; `'title'.link` is a String
// method, so only an object counts.
export const isLinkJump = (focus) => typeof focus === 'object' && Boolean(focus?.link)

// Puts the caret at the first link to note `link` (else at `snippet`'s line, else the top),
// its block in the middle of the view and glowing briefly.
export function showLink(editor, { link, snippet }) {
  const { state, view } = editor
  const spot = linkSpot(state.doc, link, snippet)
  if (!spot) {
    editor.commands.focus('start')
    return
  }
  const selection = TextSelection.create(state.doc, spot.caret)
  view.dispatch(state.tr.setSelection(selection).setMeta(LINK_FLASH_KEY, spot.block))
  view.focus()
  view.nodeDOM(spot.block)?.scrollIntoView?.({ block: 'center' })
}

// The glow `showLink` puts on a block, taken away after FLASH_MS. Decorations only: the
// document never changes.
export const LinkFlash = Extension.create({
  name: 'linkFlash',

  addProseMirrorPlugins() {
    return [
      new Plugin({
        key: LINK_FLASH_KEY,
        state: {
          // `count` tells each glow apart, so the latest one gets its full time.
          init: () => ({ glow: DecorationSet.empty, count: 0 }),
          apply(tr, value) {
            const block = tr.getMeta(LINK_FLASH_KEY)
            if (block === null) return { ...value, glow: DecorationSet.empty }
            if (block === undefined) {
              return tr.docChanged ? { ...value, glow: value.glow.map(tr.mapping, tr.doc) } : value
            }
            const node = tr.doc.nodeAt(block)
            const count = value.count + 1
            // Alternate glows run a differently named animation, so a repeat jump replays it.
            const glowClass = count % 2 ? 'link-flash' : 'link-flash link-flash-again'
            const glow = Decoration.node(block, block + node.nodeSize, { class: glowClass })
            return { glow: DecorationSet.create(tr.doc, [glow]), count }
          },
        },
        props: {
          decorations: (state) => LINK_FLASH_KEY.getState(state).glow,
        },
        view: (view) => {
          let seen = 0
          let timer
          return {
            update() {
              const { count } = LINK_FLASH_KEY.getState(view.state)
              if (count === seen) return
              seen = count
              clearTimeout(timer)
              timer = setTimeout(
                () => view.dispatch(view.state.tr.setMeta(LINK_FLASH_KEY, null)),
                FLASH_MS,
              )
            },
            destroy: () => clearTimeout(timer),
          }
        },
      }),
    ]
  },
})
