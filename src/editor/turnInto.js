import { Fragment } from '@tiptap/pm/model'
import { Selection, TextSelection } from '@tiptap/pm/state'
import { findWrapping } from '@tiptap/pm/transform'
import { blockRange, isContainer, isListItem } from './blockCommands.js'
import { BlockSelection } from './blockSelection.js'
import { HEADING_FOLDS_KEY } from './extensions/headingFolds.js'
import { toggleTitle } from './extensions/toggle.js'
import { MarkdownCodec } from './markdownCodec.js'
import { SLASH_ITEMS } from './slashCommands.js'

const codec = new MarkdownCodec()

// Block types a block can be turned into, in menu order.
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

// Node names of the ids that differ from them.
const NODE_NAMES = { text: 'paragraph', quote: 'blockquote', toggle: 'details' }
// Each list type with the item type it holds.
const LIST_ITEMS = { bulletList: 'listItem', orderedList: 'listItem', taskList: 'taskItem' }
const WRAPPERS = new Set(['blockquote', 'callout', 'details'])

// Turn-into items that apply to each of `blocks`, checked by a dry run on one block of each
// kind.
export function turnIntoItems(editor, blocks) {
  const { doc } = editor.state
  const kinds = [...new Map(blocks.map((block) => [kindOf(doc, block), block])).values()]
  return TURN_INTO_ITEMS.filter((item) => kinds.every((block) => canTurn(editor, block, item)))
}

// What decides whether `block` can turn: its type, level, callout title and first child,
// and the nodes around it.
function kindOf(doc, block) {
  const { node, pos } = block
  const $pos = doc.resolve(pos)
  return [
    node.type.name,
    node.attrs.level,
    Boolean(node.attrs.title?.trim()),
    node.firstChild?.type.name,
    $pos.parent.type.name,
    $pos.node(Math.max($pos.depth - 1, 0)).type.name,
  ].join(' ')
}

function canTurn(editor, block, item) {
  if (!block.node.isTextblock) return turnNode(editor.state.tr, block, item.id)
  if (!isContainer(editor.state.doc.resolve(block.pos).parent)) return false
  return item.run(caretIn(editor.can().chain(), editor, block)).run()
}

// The blocks Turn into changes for the selected blocks in `range`: a list counts as its
// items.
export function turnTargets(doc, range) {
  const blocks = []
  for (let pos = range.from; pos < range.to;) {
    const node = doc.nodeAt(pos)
    if (LIST_ITEMS[node.type.name]) {
      node.forEach((item, offset) => blocks.push({ node: item, pos: pos + 1 + offset }))
    } else {
      blocks.push({ node, pos })
    }
    pos += node.nodeSize
  }
  return blocks
}

// Whether `block` already is the item's type, for the menu's check mark; a list item is
// its list's type.
export function isBlockType(doc, block, item) {
  const { node } = block
  if (isListItem(node)) return doc.resolve(block.pos).parent.type.name === item.id
  if (item.id.startsWith('heading')) {
    return node.type.name === 'heading' && `heading${node.attrs.level}` === item.id
  }
  return node.type.name === (NODE_NAMES[item.id] ?? item.id)
}

export function turnBlockInto(editor, block, item) {
  const chain = block.node.isTextblock ? caretIn(editor.chain(), editor, block) : editor.chain()
  return turnStep(chain, block, item, foldedIn(editor.state)).scrollIntoView().run()
}

// Turns every block in `range` (see `turnTargets`) into `item` as one undo step, then
// selects the blocks they became.
export function turnBlocksInto(editor, range, item) {
  const { state } = editor
  const folded = foldedIn(state)
  // Last first: each change leaves the positions before it as they were.
  const chain = turnTargets(state.doc, range)
    .reverse()
    .reduce(
      (chain, block) =>
        turnStep(
          block.node.isTextblock ? caretAt(chain, block.pos + 1) : chain,
          block,
          item,
          folded,
        ),
      editor.chain(),
    )
  return chain
    .command(({ tr }) => {
      keepFolds(tr)
      tr.setSelection(turnedSelection(state.doc, tr.doc, range))
      return true
    })
    .scrollIntoView()
    .run()
}

const foldedIn = (state) => HEADING_FOLDS_KEY.getState(state)?.folded ?? []

// A text block turns at the chain's caret; other blocks by `turnNode`.
const turnStep = (chain, block, item, folded) =>
  block.node.isTextblock
    ? item.run(chain)
    : chain.command(({ tr }) => turnNode(tr, block, item.id, folded))

// What `range` of `before` became in `doc`, as a block selection: a lone list stands for
// its items. A caret at its start when that is no run of sibling blocks, as when it joined
// a list beside it.
function turnedSelection(before, doc, range) {
  // Past the changed part on either side, else the range's own ends, still in place.
  const start = before.content.findDiffStart(doc.content) ?? range.from
  const end = diffEnd(before.content, doc.content, doc.content.size) ?? 0
  const $from = stepOut(doc, Math.min(range.from, start), 1)
  const $to = stepOut(doc, Math.max(doc.content.size - before.content.size + range.to, end), -1)
  if ($from.sameParent($to) && !$from.parent.inlineContent && $from.pos < $to.pos) {
    const first = $from.pos
    const last = $to.pos - $to.nodeBefore.nodeSize
    const list = first === last && LIST_ITEMS[$from.nodeAfter.type.name] && $from.nodeAfter
    const selection = list
      ? BlockSelection.create(doc, first + 1, $to.pos - 1 - list.lastChild.nodeSize)
      : BlockSelection.create(doc, first, last)
    if (selection) return selection
  }
  return Selection.findFrom($from, 1) ?? Selection.near($from)
}

// Where fragments `a` and `b` stop matching, counted back from their ends, as a position
// in `b`, which ends at `end`; null when they match. Unlike `findDiffEnd`, attributes are
// ignored, so a list split off with a new start number still matches.
function diffEnd(a, b, end) {
  let pos = end
  for (let i = a.childCount - 1, j = b.childCount - 1; ; i -= 1, j -= 1) {
    if (i < 0 || j < 0) return i < 0 && j < 0 ? null : pos
    const childA = a.child(i)
    const childB = b.child(j)
    if (childA.type !== childB.type || (childA.isText && !childA.eq(childB))) return pos
    const inner = childA.isText ? null : diffEnd(childA.content, childB.content, pos - 1)
    if (inner !== null) return inner
    pos -= childB.nodeSize
  }
}

// `pos` moved out of the nodes it ends (`side` 1) or starts (`side` -1).
function stepOut(doc, pos, side) {
  let $pos = doc.resolve(pos)
  while ($pos.depth > 0 && pos === (side > 0 ? $pos.end() : $pos.start())) {
    pos = side > 0 ? $pos.after() : $pos.before()
    $pos = doc.resolve(pos)
  }
  return $pos
}

// Leaves a selection inside the block as it was, else puts the caret at its start.
const caretIn = (chain, editor, block) => {
  const { from, to } = editor.state.selection
  const { from: start, to: end } = blockRange(block)
  if (from > start && to < end) return chain
  return caretAt(chain, block.pos + 1)
}

// Also in a dry run, where `setTextSelection` leaves the selection as it was.
const caretAt = (chain, pos) =>
  chain.command(({ tr }) => {
    tr.setSelection(TextSelection.create(tr.doc, pos))
    return true
  })

// Turns list item, quote, callout or toggle `block` into `id` in `tr`, keeping its text
// and the selection's place in it (docs/03 §3). `folded`: positions of folded headings,
// which stay folded when they keep their type. False when it cannot.
function turnNode(tr, block, id, folded = []) {
  const { node } = block
  if (isListItem(node)) return turnListItem(tr, block, id, folded)
  if (!WRAPPERS.has(node.type.name)) return false
  if (node.type.name === (NODE_NAMES[id] ?? id)) return true
  const out = rebuild(tr.doc.type.schema, partsOf(block), id)
  return Boolean(out) && replaceBlock(tr, block, out, folded)
}

// A list type keeps the item and what is nested in it; another type takes it out of its
// list, which only a list at a note's, quote's, callout's or toggle's top level allows.
function turnListItem(tr, block, id, folded) {
  const { node, pos } = block
  const $item = tr.doc.resolve(pos)
  if ($item.parent.type.name === id) return true
  const { schema } = tr.doc.type
  if (LIST_ITEMS[id]) {
    const itemType = schema.nodes[LIST_ITEMS[id]]
    const item = node.type === itemType ? node : itemType.create(null, node.content)
    const inside = (at) => (at > pos && at < pos + node.nodeSize ? at - pos + 1 : null)
    const nodes = Fragment.from(schema.nodes[id].create(null, item))
    return replaceBlock(tr, block, { nodes, map: inside }, folded)
  }
  if (!isContainer($item.node($item.depth - 1))) return false
  const out = rebuild(schema, partsOf(block), id)
  return Boolean(out) && replaceBlock(tr, block, out, folded)
}

// `block`'s text (`lead`, a text block, or null when it starts with another block) and
// the blocks after it (`rest`), each with its position. A callout's title and a toggle's
// summary are its text; a lone empty line after them is no block.
function partsOf(block) {
  const { node, pos } = block
  const { paragraph } = node.type.schema.nodes
  if (node.type.name === 'details') {
    const summary = node.child(0)
    return {
      lead: paragraph.create(null, summary.content),
      leadPos: pos + 1,
      rest: withoutEmptyLine(node.child(1).content),
      restPos: pos + summary.nodeSize + 2,
    }
  }
  const title = node.type.name === 'callout' ? node.attrs.title.trim() : ''
  if (title) {
    const lead = titleLead(node.type.schema, title)
    return { lead, leadPos: null, rest: withoutEmptyLine(node.content), restPos: pos + 1 }
  }
  const first = node.firstChild
  if (!first.isTextblock) return { lead: null, leadPos: null, rest: node.content, restPos: pos + 1 }
  return {
    lead: first,
    leadPos: pos + 1,
    rest: node.content.cut(first.nodeSize),
    restPos: pos + first.nodeSize + 1,
  }
}

// A callout title, which holds Markdown, as a paragraph; as plain text when it reads as
// another block, such as `1. Intro`.
function titleLead(schema, title) {
  const first = codec.parse(title).content?.[0]
  if (first?.type === 'paragraph') return schema.nodeFromJSON(first)
  return schema.nodes.paragraph.create(null, schema.text(title))
}

const withoutEmptyLine = (blocks) =>
  blocks.childCount === 1 &&
  blocks.firstChild.type.name === 'paragraph' &&
  !blocks.firstChild.content.size
    ? Fragment.empty
    : blocks

// Old position `at` as `{ lead }`, an offset into the lead's text, or `{ rest }`, an offset
// into the blocks after it; null elsewhere.
function placeOf(parts, at) {
  const { lead, leadPos, rest, restPos } = parts
  if (leadPos !== null && at > leadPos && at < leadPos + lead.nodeSize)
    return { lead: at - leadPos - 1 }
  if (at >= restPos && at <= restPos + rest.size) return { rest: at - restPos }
  return null
}

// The blocks `parts` become as `id`: `nodes`, `map` from an old position to an offset in
// them, and `finish`, steps run once they are in place at `start`. Null if it cannot be.
// - Text, heading, code or list: the lead becomes that block, the rest follows it.
// - Quote, callout or toggle: wraps the lead and the rest.
function rebuild(schema, parts, id) {
  const { lead, rest } = parts
  const nodes = schema.nodes
  const offset = (at, leadAt, restAt) => {
    const place = placeOf(parts, at)
    if (!place) return null
    return 'lead' in place ? leadAt(place.lead) : restAt + place.rest
  }
  const text = textType(schema, id)
  if (text || LIST_ITEMS[id]) {
    if (!lead) return null
    return {
      nodes: Fragment.from(lead).append(rest),
      map: (at) => offset(at, (inLead) => 1 + inLead, lead.nodeSize),
      finish: (tr, start) => {
        const { type, attrs } = text ?? { type: nodes.paragraph }
        if (lead.type !== type || (attrs && lead.attrs.level !== attrs.level)) {
          tr.setBlockType(start, start + lead.nodeSize, type, attrs)
        }
        if (!LIST_ITEMS[id]) return
        const $start = tr.doc.resolve(start)
        const range = $start.blockRange(tr.doc.resolve(start + $start.nodeAfter.nodeSize))
        tr.wrap(range, findWrapping(range, nodes[id]))
      },
    }
  }
  if (id === 'quote' || id === 'callout') {
    const leadSize = lead?.nodeSize ?? 0
    const wrapper = nodes[NODE_NAMES[id] ?? id].create(null, lead ? rest.addToStart(lead) : rest)
    return {
      nodes: Fragment.from(wrapper),
      map: (at) => offset(at, (inLead) => 2 + inLead, 1 + leadSize),
    }
  }
  if (id === 'toggle') {
    if (lead?.type.spec.code) return null
    const summary = nodes.detailsSummary.create(null, lead && toggleTitle(lead, 0).title)
    const body = nodes.detailsContent.create(null, rest.size ? rest : nodes.paragraph.create())
    return {
      nodes: Fragment.from(nodes.details.create({ open: true }, [summary, body])),
      map: (at) =>
        offset(at, (inLead) => 2 + toggleTitle(lead, inLead).caret, summary.nodeSize + 2),
    }
  }
  return null
}

// The text block type and attributes behind `id`; null for the other types.
function textType(schema, id) {
  const { paragraph, heading, codeBlock } = schema.nodes
  if (id === 'text') return { type: paragraph }
  if (id === 'codeBlock') return { type: codeBlock }
  if (id.startsWith('heading')) return { type: heading, attrs: { level: Number(id.slice(7)) } }
  return null
}

// Puts `out.nodes` where `block` was, a list item's list split around them, then runs
// `out.finish`, joins lists that now touch and moves the selection along. A selection
// `out.map` cannot place goes to the start of the new blocks, and a folded heading in it
// that keeps its type stays folded.
function replaceBlock(tr, block, out, folded) {
  const { anchor, head } = tr.selection
  const { from, to, nodes, start } = splitAround(tr.doc, block, out.nodes)
  tr.replaceWith(from, to, nodes)
  const steps = tr.steps.length
  out.finish?.(tr, start)
  const placed = tr.mapping.slice(steps)
  joinLists(tr, placed.map(start, -1), placed.map(start + out.nodes.size, 1))
  const mapping = tr.mapping.slice(steps)
  const map = (at) => {
    const offset = out.map(at)
    return offset === null ? null : mapping.map(start + offset)
  }
  const [newAnchor, newHead] = [map(anchor), map(head)]
  const selection =
    newAnchor !== null && newHead !== null
      ? TextSelection.between(tr.doc.resolve(newAnchor), tr.doc.resolve(newHead))
      : Selection.findFrom(tr.doc.resolve(mapping.map(start, -1)), 1)
  if (selection) tr.setSelection(selection)
  const { node, pos } = block
  const kept = folded.flatMap((at) => {
    if (at <= pos || at >= pos + node.nodeSize) return []
    const moved = map(at + 1)
    if (moved === null) return []
    const $moved = tr.doc.resolve(moved)
    const same = $moved.depth > 0 && $moved.parent.sameMarkup(node.nodeAt(at - pos - 1))
    return same ? [$moved.before()] : []
  })
  keepFolds(tr, kept)
  return true
}

// Adds `kept` to the folded headings `tr` keeps, moving those kept before along the steps
// since: several blocks may turn in one transaction.
function keepFolds(tr, kept = []) {
  const prior = tr.getMeta(HEADING_FOLDS_KEY)
  const moved = (prior?.fold ?? []).map((at) => tr.mapping.slice(prior.steps).map(at))
  const fold = [...kept, ...moved]
  if (fold.length) tr.setMeta(HEADING_FOLDS_KEY, { fold, steps: tr.steps.length })
}

// What replaces `block` with `nodes`: a list item's list splits into the items before
// and after it, a numbered one keeping its numbers. `start` is where `nodes` begin.
function splitAround(doc, block, nodes) {
  const { node, pos } = block
  if (!isListItem(node)) return { from: pos, to: pos + node.nodeSize, nodes, start: pos }
  const $item = doc.resolve(pos)
  const list = $item.parent
  const listPos = $item.before()
  const offset = pos - listPos - 1
  const before = list.content.cut(0, offset)
  const after = list.content.cut(offset + node.nodeSize)
  const attrs =
    list.type.name === 'orderedList'
      ? { ...list.attrs, start: (list.attrs.start ?? 1) + $item.index() + 1 }
      : list.attrs
  return {
    from: listPos,
    to: listPos + list.nodeSize,
    nodes: Fragment.from(before.size ? list.copy(before) : null)
      .append(nodes)
      .append(Fragment.from(after.size ? list.type.create(attrs, after) : null)),
    start: listPos + (before.size ? before.size + 2 : 0),
  }
}

// Joins lists of one type that touch from `from` to `to`: Markdown reads them as one.
function joinLists(tr, from, to) {
  const $from = tr.doc.resolve(from)
  const parent = $from.parent
  const joins = []
  parent.forEach((child, offset, index) => {
    const at = $from.start() + offset
    const joinable =
      index > 0 && child.type.name in LIST_ITEMS && parent.child(index - 1).type === child.type
    if (joinable && at >= from && at <= to) joins.push(at)
  })
  for (const at of joins.reverse()) tr.join(at)
}
