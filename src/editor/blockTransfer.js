import { Plugin, PluginKey, Selection } from '@tiptap/pm/state'
import { Mapping } from '@tiptap/pm/transform'
import { blocksMarkdown, isListItem, removeBlocks } from './blockCommands.js'
import { linkTarget } from './pageLinks.js'

// Longest page title taken from a block's text.
const MAX_TITLE_CHARS = 60

const BLOCKS_GONE = { message: 'Those blocks were deleted before they could move.' }

// Title for a page made from the blocks in `range`: the first line of text in them, cut at
// a word. Empty when they hold no text; the vault names such a page "Untitled".
export function pageTitle(doc, range) {
  let text = ''
  doc.nodesBetween(range.from, range.to, (node) => {
    if (text) return false
    if (node.isTextblock) text = node.textContent.replace(/\s+/g, ' ').trim()
    return !node.isTextblock
  })
  if (text.length <= MAX_TITLE_CHARS) return text
  const cut = text.slice(0, MAX_TITLE_CHARS + 1).lastIndexOf(' ')
  return text.slice(0, cut > 0 ? cut : MAX_TITLE_CHARS).trimEnd()
}

// Takes the blocks in `range` out of the note in one vault commit with their new home
// (docs/03 §3), then shows the note as written:
// - `to`: `{ kind: 'newPage' }` turns them into a sub-page, linked in their place;
//   `{ kind: 'note', path }` appends them to that note.
// - `vault.exclusive(write)`: the note saver's `exclusive`.
// - `vault.subPagePath(title)`, `vault.moveBlocks(base, body, blocks, to)`: this note's
//   vault calls (see vault.js).
// Resolves to where they went: `to`, with the new page's `path` and `title`.
export async function transferBlocks(editor, codec, range, to, vault) {
  const mapping = new Mapping()
  const track = ({ transaction }) => mapping.appendMapping(transaction.mapping)
  editor.on('transaction', track)
  // The blocks where edits made meanwhile moved them; null once they were deleted.
  const current = () => {
    const from = mapping.map(range.from, 1)
    const end = mapping.map(range.to, -1)
    return from < end ? { from, to: end } : null
  }
  let target = to
  const lock = new PluginKey('blockTransferLock')
  try {
    await vault.exclusive(async (base) => {
      if (!current()) throw BLOCKS_GONE
      // Typing inside the blocks while they move would be lost, so it waits for the write.
      editor.registerPlugin(lockPlugin(lock, current))
      if (to.kind === 'newPage') {
        const title = pageTitle(editor.state.doc, current())
        target = { kind: 'newPage', title, path: await vault.subPagePath(title) }
      }
      const blocks = current()
      if (!blocks) throw BLOCKS_GONE
      const kept = takeOut(editor.state.tr, blocks, target)
      const note = await vault.moveBlocks(
        base,
        codec.serialize(kept.doc.toJSON()),
        blocksMarkdown(codec, editor.state.doc, blocks),
        target,
      )
      // The blocks now live in the vault elsewhere, so undo must not bring a copy back.
      // Gone only if the whole note reloaded; the next save then writes what it shows.
      const now = current()
      if (now) {
        const done = takeOut(editor.state.tr, now, target).setMeta(lock, true)
        editor.view.dispatch(done.setMeta('addToHistory', false).scrollIntoView())
      }
      return note
    })
  } finally {
    editor.off('transaction', track)
    if (!editor.isDestroyed && lock.get(editor.state)) editor.unregisterPlugin(lock)
  }
  return target
}

// Refuses edits inside the blocks at `range()`, except the move's own (meta on `key`) and
// whole-note loads (`preventUpdate`).
function lockPlugin(key, range) {
  return new Plugin({
    key,
    filterTransaction: (tr) => {
      if (!tr.docChanged || tr.getMeta(key) || tr.getMeta('preventUpdate')) return true
      let { from, to } = range()
      for (const map of tr.mapping.maps) {
        let touched = false
        map.forEach((start, end) => {
          if (end > from && start < to) touched = true
        })
        if (touched) return false
        from = map.map(from, 1)
        to = map.map(to, -1)
      }
      return true
    },
  })
}

// `tr` with the blocks in `range` removed, or replaced by a link to a new page.
function takeOut(tr, range, to) {
  if (to.kind !== 'newPage') return removeBlocks(tr, range)
  const { nodes } = tr.doc.type.schema
  const link = nodes.paragraph.create(null, nodes.wikilink.create({ target: linkTarget(to.path) }))
  // List items keep their place in the list.
  const first = tr.doc.nodeAt(range.from)
  const block = isListItem(first) ? first.type.create(null, link) : link
  tr.replaceWith(range.from, range.to, block)
  return tr.setSelection(Selection.near(tr.doc.resolve(range.from + block.nodeSize), -1))
}
