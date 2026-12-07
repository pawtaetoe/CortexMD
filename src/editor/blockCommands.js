import { closeHistory } from '@tiptap/pm/history'
import { NodeSelection, Selection, TextSelection } from '@tiptap/pm/state'
import { MAX_MOVED, measure, play } from '../ui/flip.js'
import { BlockSelection } from './blockSelection.js'

// Nodes whose children are blocks of their own, each with a handle (docs/03 §3).
const CONTAINERS = new Set(['doc', 'blockquote', 'callout', 'detailsContent'])
const LIST_ITEMS = new Set(['listItem', 'taskItem'])

export const isListItem = (node) => LIST_ITEMS.has(node.type.name)

export const isContainer = (node) => CONTAINERS.has(node.type.name)

const isBlock = (node, parent) => isListItem(node) || isContainer(parent)

// The block `{ node, pos }` holding `pos`: the innermost list item, or child of the note
// or of a quote or callout. Between blocks, the one after. `null` past the last block.
export function blockAt(doc, pos) {
  const $pos = doc.resolve(pos)
  const after = $pos.nodeAfter
  if (!$pos.parent.inlineContent && after && isBlock(after, $pos.parent))
    return { node: after, pos }
  for (let depth = $pos.depth; depth > 0; depth -= 1) {
    if (isBlock($pos.node(depth), $pos.node(depth - 1))) {
      return { node: $pos.node(depth), pos: $pos.before(depth) }
    }
  }
  return null
}

// The block the caret or selected node is in.
export function currentBlock(state) {
  const { selection } = state
  if (selection instanceof NodeSelection) {
    const block = blockAt(state.doc, selection.from)
    if (block?.pos === selection.from) return block
  }
  return blockAt(state.doc, selection.from)
}

// `block` if `doc` still has it in place, else null: the note changed under a menu.
export const liveBlock = (doc, block) =>
  block.pos <= doc.content.size && doc.nodeAt(block.pos) === block.node ? block : null

const blockEnd = (block) => block.pos + block.node.nodeSize

// `{ from, to }` around `block`. Block commands act on such a range of sibling blocks.
export const blockRange = (block) => ({ from: block.pos, to: blockEnd(block) })

// The selected blocks, else the caret's block, as a range; null past the last block.
export function selectedRange(state) {
  if (state.selection instanceof BlockSelection) {
    return { from: state.selection.from, to: state.selection.to }
  }
  const block = currentBlock(state)
  return block ? blockRange(block) : null
}

// Whether the blocks in `range` can move a step: `step` -1 is up, 1 is down.
export const canMoveBlocks = (doc, range, step) => moveTarget(doc, range, step) !== null

// Moves the blocks in `range` one step (docs/03 §3): past their neighbour, into a quote,
// callout or open toggle next to them, or out of the one holding them at either end.
export function moveBlocks(editor, range, step) {
  const { doc } = editor.state
  const target = moveTarget(doc, range, step)
  if (!target) return false
  const blocks = doc.slice(range.from, range.to).content
  const { unwrap } = target
  const ends = [
    range.from,
    range.to,
    target.at,
    target.to,
    unwrap?.pos,
    unwrap && unwrap.pos + unwrap.node.nodeSize,
  ].filter(Number.isInteger)
  const span = { from: Math.min(...ends), to: Math.max(...ends) }
  const moved = new Set()
  blocks.forEach((node) => moved.add(node))
  return withMotion(editor.view, span, moved, () => {
    let mapping = null
    run(editor, (tr) => {
      mapping = tr.mapping
      // Each move its own undo step, however quick the presses.
      closeHistory(tr)
      if (unwrap) {
        tr.replaceWith(unwrap.pos, unwrap.pos + unwrap.node.nodeSize, blocks)
        keepSelectionIn(tr, editor.state.selection, range, unwrap.pos)
        return
      }
      // A callout or toggle they leave keeps an empty line, as it must hold a block.
      if (target.emptied)
        tr.replaceWith(range.from, range.to, doc.type.schema.nodes.paragraph.create())
      else tr.delete(range.from, range.to)
      const newPos = tr.mapping.map(target.at)
      tr.replaceWith(newPos, tr.mapping.map(target.to ?? target.at), blocks)
      keepSelectionIn(tr, editor.state.selection, range, newPos)
    })
    return mapping
  })
}

// Runs `move`, which changes the blocks in `span` and returns its mapping, then slides
// the blocks that moved (docs/03 §4); with reduced motion only `moved` fade in.
function withMotion(view, span, moved, move) {
  const before = measureBlocks(view, span)
  const mapping = move()
  const now = { from: mapping.map(span.from, -1), to: mapping.map(span.to, 1) }
  playBlocks(view, before, now, moved, true)
  return true
}

// Where the shown blocks in `span` (inner ones too) and the first ones after it sit, before
// a change there, for `playBlocks`.
export function measureBlocks(view, span) {
  const origin = scroller(view)
  const at = measure(blockElements(view, span, () => true).found, origin)
  return { at, origin, scroll: origin.scrollTop }
}

// Slides the blocks that moved since `before` (from `measureBlocks`), now about `span`, and
// fades in the new ones of `placed`, the blocks the change put in place; with reduced
// motion only `placed` fade in. Call once ProseMirror has drawn the change. Blocks are known
// by node, as a moved node is the same object after. Unless the change `scrolled` to the
// selection, ProseMirror kept the top of the view in place, so blocks slide from where
// they showed on screen. A placed block shown twice (a copy-drop reuses the node) can't
// be told from its copy, so then everything jumps.
export function playBlocks(view, before, span, placed, scrolled) {
  const { origin } = before
  const shift = scrolled ? 0 : origin.scrollTop - before.scroll
  const from = new Map([...before.at].map(([node, at]) => [node, { ...at, y: at.y + shift }]))
  // Only the outermost block that persists or is new moves; its inner blocks go with it.
  const { found: now, twice } = blockElements(
    view,
    span,
    (node) => !from.has(node) && !placed.has(node),
  )
  if ([...placed].some((node) => twice.has(node))) return
  const added = new Map([...now].filter(([node]) => placed.has(node) && !from.has(node)))
  play(from, now, origin, placed, added)
}

// The blocks of the shown note as `found`, a Map of node to element: those in `span`, looking
// inside one when `descend(node)`, then the first `MAX_MOVED` + 1 after it, which the change
// may shift (more in sight jump anyway). A node found twice goes in `twice` instead, as it
// can't be told apart.
function blockElements(view, span, descend) {
  const found = new Map()
  const twice = new Set()
  const { doc } = view.state
  let after = 0
  doc.nodesBetween(span.from, doc.content.size, (node, pos, parent) => {
    if (after > MAX_MOVED) return false
    if (!isBlock(node, parent)) return true
    const outside = pos >= span.to
    if (outside) after += 1
    const element = view.nodeDOM(pos)
    if (element instanceof HTMLElement) {
      if (found.has(node)) twice.add(node)
      found.set(node, element)
    }
    return !outside && descend(node)
  })
  for (const node of twice) found.delete(node)
  return { found, twice }
}

// The element the note scrolls in, so only blocks in sight move; else the note itself.
function scroller(view) {
  for (let at = view.dom.parentElement; at; at = at.parentElement) {
    if (/auto|scroll/.test(getComputedStyle(at).overflowY)) return at
  }
  return view.dom
}

// Where the blocks in `range` go one `step`, as `{ at }` before the move, or `{ at, to }`
// for the empty line of a body they fill; `emptied` when they leave their callout or toggle
// empty, and `unwrap`, the quote they replace, when they leave it empty. Null when they
// can't move: at the end of a list or of the note, or out into a list item.
function moveTarget(doc, range, step) {
  const $from = doc.resolve(range.from)
  const blocks = doc.slice(range.from, range.to).content
  const neighbour = step < 0 ? $from.nodeBefore : doc.resolve(range.to).nodeAfter
  if (neighbour) {
    const neighbourPos = step < 0 ? range.from - neighbour.nodeSize : range.to
    const body = bodyOf(neighbour, neighbourPos)
    if (body && isEmptyBody(body.node) && body.node.canReplace(0, 1, blocks)) {
      return { at: body.pos + 1, to: body.pos + body.node.nodeSize - 1 }
    }
    const index = step < 0 ? body?.node.childCount : 0
    if (body?.node.canReplace(index, index, blocks)) {
      return { at: step < 0 ? body.pos + body.node.nodeSize - 1 : body.pos + 1 }
    }
    return { at: step < 0 ? neighbourPos : range.to + neighbour.nodeSize }
  }
  const { parent } = $from
  if (parent.type.name === 'doc' || !isContainer(parent)) return null
  const depth = parent.type.name === 'detailsContent' ? $from.depth - 1 : $from.depth
  const container = { node: $from.node(depth), pos: $from.before(depth) }
  const holder = $from.node(depth - 1)
  // Never out into a list item, where they would lose their handle.
  if (!isContainer(holder)) return null
  const index = $from.index(depth - 1)
  const emptied = range.to - range.from === parent.content.size
  if (emptied && container.node.type.name === 'blockquote') {
    return holder.canReplace(index, index + 1, blocks) ? { unwrap: container } : null
  }
  const at = step < 0 ? index : index + 1
  if (!holder.canReplace(at, at, blocks)) return null
  return { at: step < 0 ? container.pos : container.pos + container.node.nodeSize, emptied }
}

// `{ node, pos }` of the node holding the blocks of a quote, callout or open toggle; null
// for any other block, and for a closed toggle, which is moved past whole.
function bodyOf(node, pos) {
  if (node.type.name === 'details') {
    return node.attrs.open
      ? { node: node.lastChild, pos: pos + 1 + node.firstChild.nodeSize }
      : null
  }
  return isContainer(node) ? { node, pos } : null
}

// Whether a body holds only an empty line, as one a block left does.
const isEmptyBody = (body) =>
  body.childCount === 1 &&
  body.firstChild.type.name === 'paragraph' &&
  body.firstChild.content.size === 0

// Inserts a copy of the blocks in `range` after them, with the selection in the copy.
export function duplicateBlocks(editor, range) {
  const blocks = editor.state.doc.slice(range.from, range.to).content
  return run(editor, (tr) => {
    tr.insert(range.to, blocks)
    keepSelectionIn(tr, editor.state.selection, range, range.to)
  })
}

// Removes the blocks in `range` in `tr`, and a list or quote they leave empty; the caret
// goes to the block before.
export function removeBlocks(tr, range) {
  tr.deleteRange(range.from, range.to)
  const $pos = tr.doc.resolve(Math.min(tr.mapping.map(range.from), tr.doc.content.size))
  return tr.setSelection(Selection.near($pos, -1))
}

export const deleteBlocks = (editor, range) => run(editor, (tr) => removeBlocks(tr, range))

// The blocks in `range` alone as Markdown; list items keep their list's marker and numbers.
export function blocksMarkdown(codec, doc, range) {
  const nodes = doc.slice(range.from, range.to).content.toJSON()
  const $from = doc.resolve(range.from)
  if (!isListItem($from.nodeAfter)) return codec.serialize({ type: 'doc', content: nodes })
  const list = $from.parent
  const attrs =
    list.type.name === 'orderedList'
      ? { ...list.attrs, start: (list.attrs.start ?? 1) + $from.index() }
      : list.attrs
  return codec.serialize({
    type: 'doc',
    content: [{ type: list.type.name, attrs, content: nodes }],
  })
}

// Starts dragging `block`, with any blocks selected along with it, using ProseMirror's own
// drop handling, which moves them on drop and shows the drop cursor.
export function startBlockDrag(view, block, dataTransfer) {
  const current = view.state.selection
  const withSelected =
    current instanceof BlockSelection && block.pos >= current.from && block.pos < current.to
  const selection = withSelected ? current : NodeSelection.create(view.state.doc, block.pos)
  if (!withSelected) view.dispatch(view.state.tr.setSelection(selection))
  const slice = selection.content()
  const { dom, text } = view.serializeForClipboard(slice)
  dataTransfer.clearData()
  dataTransfer.setData('text/html', dom.innerHTML)
  dataTransfer.setData('text/plain', text)
  dataTransfer.effectAllowed = 'copyMove'
  // Without `node`, the drop deletes the current selection: the selected blocks.
  view.dragging = withSelected ? { slice, move: true } : { slice, move: true, node: selection }
}

function run(editor, change) {
  return editor
    .chain()
    .command(({ tr }) => {
      change(tr)
      return true
    })
    .scrollIntoView()
    .run()
}

// The blocks in `range` moved to `newPos`: a selection inside them moves along; any other
// selection becomes the first spot in them (the block itself when it holds no text).
function keepSelectionIn(tr, selection, range, newPos) {
  const shift = newPos - range.from
  const inside = selection.from >= range.from && selection.to <= range.to
  if (inside && selection instanceof BlockSelection) {
    tr.setSelection(
      BlockSelection.create(tr.doc, selection.anchorBlock + shift, selection.headBlock + shift),
    )
  } else if (inside && selection instanceof NodeSelection) {
    tr.setSelection(NodeSelection.create(tr.doc, selection.from + shift))
  } else if (inside && selection instanceof TextSelection) {
    tr.setSelection(TextSelection.create(tr.doc, selection.anchor + shift, selection.head + shift))
  } else {
    tr.setSelection(
      Selection.findFrom(tr.doc.resolve(newPos), 1) ?? Selection.near(tr.doc.resolve(newPos)),
    )
  }
}
