import { NodeSelection, Selection, TextSelection } from '@tiptap/pm/state'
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

// Whether `block` has a neighbour to swap with: `step` -1 is up, 1 is down.
export function canMoveBlock(doc, block, step) {
  const $pos = doc.resolve(block.pos)
  const index = $pos.index()
  return step < 0 ? index > 0 : index < $pos.parent.childCount - 1
}

// Swaps `block` with its neighbour inside the same list, note, quote or callout.
export function moveBlock(editor, block, step) {
  const { doc } = editor.state
  if (!canMoveBlock(doc, block, step)) return false
  const $pos = doc.resolve(block.pos)
  const neighbour = $pos.parent.child($pos.index() + step)
  const from = step < 0 ? block.pos - neighbour.nodeSize : block.pos
  const to = step < 0 ? blockEnd(block) : blockEnd(block) + neighbour.nodeSize
  const order = step < 0 ? [block.node, neighbour] : [neighbour, block.node]
  const newPos = step < 0 ? from : from + neighbour.nodeSize
  return run(editor, (tr) => {
    tr.replaceWith(from, to, order)
    keepSelectionIn(tr, editor.state.selection, block, newPos)
  })
}

// Inserts a copy of `block` after it, with the caret in the copy.
export function duplicateBlock(editor, block) {
  const end = blockEnd(block)
  return run(editor, (tr) => {
    tr.insert(end, block.node)
    keepSelectionIn(tr, editor.state.selection, block, end)
  })
}

// Removes `block`, and a list or quote it leaves empty; the caret goes to the block before.
export function deleteBlock(editor, block) {
  return run(editor, (tr) => {
    tr.deleteRange(block.pos, blockEnd(block))
    const $pos = tr.doc.resolve(Math.min(tr.mapping.map(block.pos), tr.doc.content.size))
    tr.setSelection(Selection.near($pos, -1))
  })
}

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

// `block` alone as Markdown; a list item keeps its list's marker and number.
export function blockMarkdown(codec, doc, block) {
  const node = block.node.toJSON()
  const $pos = doc.resolve(block.pos)
  if (!isListItem(block.node)) return codec.serialize({ type: 'doc', content: [node] })
  const list = $pos.parent
  const attrs =
    list.type.name === 'orderedList'
      ? { ...list.attrs, start: (list.attrs.start ?? 1) + $pos.index() }
      : list.attrs
  return codec.serialize({
    type: 'doc',
    content: [{ type: list.type.name, attrs, content: [node] }],
  })
}

// Starts dragging `block` with ProseMirror's own drop handling, which moves it on drop
// and shows the drop cursor.
export function startBlockDrag(view, block, dataTransfer) {
  const selection = NodeSelection.create(view.state.doc, block.pos)
  view.dispatch(view.state.tr.setSelection(selection))
  const slice = selection.content()
  const { dom, text } = view.serializeForClipboard(slice)
  dataTransfer.clearData()
  dataTransfer.setData('text/html', dom.innerHTML)
  dataTransfer.setData('text/plain', text)
  dataTransfer.effectAllowed = 'copyMove'
  view.dragging = { slice, move: true, node: selection }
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

// The block moved to `newPos`: a selection inside it moves along; any other selection
// becomes the first spot in the block (the block itself when it holds no text).
function keepSelectionIn(tr, selection, block, newPos) {
  const shift = newPos - block.pos
  const inside = selection.from >= block.pos && selection.to <= blockEnd(block)
  if (inside && selection instanceof NodeSelection) {
    tr.setSelection(NodeSelection.create(tr.doc, selection.from + shift))
  } else if (inside && selection instanceof TextSelection) {
    tr.setSelection(TextSelection.create(tr.doc, selection.anchor + shift, selection.head + shift))
  } else {
    tr.setSelection(
      Selection.findFrom(tr.doc.resolve(newPos), 1) ?? Selection.near(tr.doc.resolve(newPos)),
    )
  }
}
