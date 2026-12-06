import { NodeSelection, Selection, TextSelection } from '@tiptap/pm/state'
import { BlockSelection } from './blockSelection.js'
import { SLASH_ITEMS } from './slashCommands.js'

// Nodes whose children are blocks of their own, each with a handle (docs/03 §3).
const CONTAINERS = new Set(['doc', 'blockquote', 'callout', 'detailsContent'])
const LIST_ITEMS = new Set(['listItem', 'taskItem'])

// Block types a text block can be turned into, in menu order.
const TURN_INTO_IDS = [
  'text',
  'heading1',
  'heading2',
  'heading3',
  'bulletList',
  'orderedList',
  'taskList',
  'toggle',
  'quote',
  'callout',
  'codeBlock',
]
export const TURN_INTO_ITEMS = TURN_INTO_IDS.map((id) => SLASH_ITEMS.find((item) => item.id === id))

export const isListItem = (node) => LIST_ITEMS.has(node.type.name)

const isBlock = (node, parent) => isListItem(node) || CONTAINERS.has(parent.type.name)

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

// Whether `range` has a neighbour to swap with: `step` -1 is up, 1 is down.
export function canMoveBlocks(doc, range, step) {
  if (step < 0) return doc.resolve(range.from).index() > 0
  const $end = doc.resolve(range.to)
  return $end.index() < $end.parent.childCount
}

export const canMoveBlock = (doc, block, step) => canMoveBlocks(doc, blockRange(block), step)

// Swaps the blocks in `range` with their neighbour inside the same list, note, quote or
// callout.
export function moveBlocks(editor, range, step) {
  const { doc } = editor.state
  if (!canMoveBlocks(doc, range, step)) return false
  const blocks = doc.slice(range.from, range.to).content
  const neighbour = step < 0 ? doc.resolve(range.from).nodeBefore : doc.resolve(range.to).nodeAfter
  const from = step < 0 ? range.from - neighbour.nodeSize : range.from
  const to = step < 0 ? range.to : range.to + neighbour.nodeSize
  const order = step < 0 ? blocks.addToEnd(neighbour) : blocks.addToStart(neighbour)
  const newPos = step < 0 ? from : from + neighbour.nodeSize
  return run(editor, (tr) => {
    tr.replaceWith(from, to, order)
    keepSelectionIn(tr, editor.state.selection, range, newPos)
  })
}

export const moveBlock = (editor, block, step) => moveBlocks(editor, blockRange(block), step)

// Inserts a copy of the blocks in `range` after them, with the selection in the copy.
export function duplicateBlocks(editor, range) {
  const blocks = editor.state.doc.slice(range.from, range.to).content
  return run(editor, (tr) => {
    tr.insert(range.to, blocks)
    keepSelectionIn(tr, editor.state.selection, range, range.to)
  })
}

export const duplicateBlock = (editor, block) => duplicateBlocks(editor, blockRange(block))

// Removes the blocks in `range` in `tr`, and a list or quote they leave empty; the caret
// goes to the block before.
export function removeBlocks(tr, range) {
  tr.deleteRange(range.from, range.to)
  const $pos = tr.doc.resolve(Math.min(tr.mapping.map(range.from), tr.doc.content.size))
  return tr.setSelection(Selection.near($pos, -1))
}

export const deleteBlocks = (editor, range) => run(editor, (tr) => removeBlocks(tr, range))

export const deleteBlock = (editor, block) => deleteBlocks(editor, blockRange(block))

// Turn-into items that apply to `block`; only text blocks outside lists change type.
export function turnIntoItems(editor, block) {
  const parent = editor.state.doc.resolve(block.pos).parent
  if (!block.node.isTextblock || !CONTAINERS.has(parent.type.name)) return []
  return TURN_INTO_ITEMS.filter((item) =>
    item.run(caretIn(editor.can().chain(), editor, block)).run(),
  )
}

// Whether `block` already is the item's type, for the menu's check mark.
export function isBlockType(block, item) {
  const { node } = block
  if (item.id === 'text') return node.type.name === 'paragraph'
  if (item.id.startsWith('heading')) {
    return node.type.name === 'heading' && `heading${node.attrs.level}` === item.id
  }
  return node.type.name === item.id
}

export function turnBlockInto(editor, block, item) {
  return item
    .run(caretIn(editor.chain(), editor, block))
    .scrollIntoView()
    .run()
}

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

export const blockMarkdown = (codec, doc, block) => blocksMarkdown(codec, doc, blockRange(block))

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

// Leaves a selection inside the block as it was, else puts the caret at its start.
const caretIn = (chain, editor, block) => {
  const { from, to } = editor.state.selection
  if (from > block.pos && to < blockEnd(block)) return chain
  return chain.setTextSelection(block.pos + 1)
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
