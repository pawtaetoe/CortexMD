import { Fragment } from '@tiptap/pm/model'
import { EditorState, Selection, TextSelection } from '@tiptap/pm/state'
import { findWrapping } from '@tiptap/pm/transform'
import { blockRange, isContainer, isListItem } from './blockCommands.js'
import { BlockSelection } from './blockSelection.js'
import { writeAsText } from './codeText.js'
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
const nodeName = (id) => NODE_NAMES[id] ?? id
// Whether a list in `node` lets its items become other blocks: a note, quote, callout or
// toggle, or the list item it is nested in, where they stay.
const holdsBlocks = (node) => isContainer(node) || isListItem(node)

// Turn-into items that apply to each of `blocks`, checked by a dry run on one block of each
// kind. Several blocks of `range` go in one quote, callout or toggle, dry-run as a whole.
export function turnIntoItems(editor, blocks, range) {
  const { state } = editor
  const kinds = [...new Map(blocks.map((block) => [kindOf(state.doc, block), block])).values()]
  const wrapsAll = (item) => range && blocks.length > 1 && WRAPPERS.has(nodeName(item.id))
  return TURN_INTO_ITEMS.filter((item) =>
    wrapsAll(item)
      ? wrapBlocks(state.tr, range, item.id)
      : kinds.every((block) => canTurn(editor, block, item)),
  )
}

// What decides whether `block` can turn: its type, level, callout title and first child,
// whether it or that child is a source block, and the nodes around it.
function kindOf(doc, block) {
  const { node, pos } = block
  const $pos = doc.resolve(pos)
  return [
    node.type.name,
    node.attrs.level,
    node.attrs.source,
    Boolean(node.attrs.title?.trim()),
    node.firstChild?.type.name,
    node.firstChild?.attrs.source,
    $pos.parent.type.name,
    $pos.node(Math.max($pos.depth - 1, 0)).type.name,
  ].join(' ')
}

function canTurn(editor, block, item) {
  if (!block.node.isTextblock) return turnNode(editor.state.tr, block, item.id)
  if (!isContainer(editor.state.doc.resolve(block.pos).parent)) return false
  // In a list, a toggle's title or a text block, its Markdown would be plain text.
  if (block.node.attrs.source && !['quote', 'callout'].includes(item.id)) return false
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
  return node.type.name === nodeName(item.id)
}

export function turnBlockInto(editor, block, item) {
  const chain = block.node.isTextblock ? caretIn(editor.chain(), editor, block) : editor.chain()
  return turnStep(chain, block, item, foldedIn(editor.state)).scrollIntoView().run()
}

// Turns every block in `range` (see `turnTargets`) into `item` as one undo step, then
// selects the blocks they became. A quote, callout or toggle wraps them all in one,
// unless every block already is one.
export function turnBlocksInto(editor, range, item) {
  const { state } = editor
  const folded = foldedIn(state)
  const targets = turnTargets(state.doc, range)
  if (WRAPPERS.has(nodeName(item.id))) {
    if (targets.every((block) => isBlockType(state.doc, block, item))) return true
    return finishTurn(
      editor.chain().command(({ tr }) => wrapBlocks(tr, range, item.id, folded)),
      state,
      range,
    )
  }
  // Last first: each change leaves the positions before it as they were.
  const chain = targets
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
  return finishTurn(chain, state, range)
}

// Keeps the folds and selects what `range` of `state` became.
const finishTurn = (chain, state, range) =>
  chain
    .command(({ tr }) => {
      keepFolds(tr)
      tr.setSelection(turnedSelection(state.doc, tr.doc, range))
      return true
    })
    .scrollIntoView()
    .run()

// Wraps the sibling blocks in `range` in one quote, callout or toggle `id`, as one block's
// parts are wrapped: the first block's text leads, the others follow it. False outside a
// note, quote, callout or toggle, or a list in one or nested in a list item.
// - The first block of that type gives its attributes, such as a callout's kind.
function wrapBlocks(tr, range, id, folded = []) {
  const $from = tr.doc.resolve(range.from)
  const inList = LIST_ITEMS[$from.parent.type.name]
  const holder = inList ? $from.node($from.depth - 1) : $from.parent
  if (!(inList ? holdsBlocks(holder) : isContainer(holder))) return false
  const type = nodeName(id)
  const blocks = []
  let attrs = null
  for (let pos = range.from; pos < range.to;) {
    const node = tr.doc.nodeAt(pos)
    const first = !blocks.length
    if (!attrs && node.type.name === type) {
      attrs = first || type !== 'callout' ? node.attrs : { ...node.attrs, title: '' }
    }
    blocks.push(wrapParts({ node, pos }, type, first))
    pos += node.nodeSize
  }
  const joined = blocks.slice(1).reduce(
    (parts, { lead, leadPos, rest, spans }) => ({
      ...parts,
      rest: parts.rest.append(Fragment.from(lead)).append(rest),
      spans: [...parts.spans, ...(lead ? [{ pos: leadPos, size: lead.nodeSize }] : []), ...spans],
    }),
    blocks[0],
  )
  const out = rebuild(tr.doc.type.schema, joined, id, attrs)
  if (!out) return false
  const turn = (each) => replaceBlocks(each, range.from, range.to, out, folded)
  return turnKept(tr, range.from, isListItem(holder), turn)
}

// `block`'s parts in a container of `type`, `first` when it leads:
// - A leading callout keeps its title as the new callout's.
// - An empty toggle title after the first block is no line, as an empty callout title.
function wrapParts(block, type, first) {
  const { node, pos } = block
  if (first && type === 'callout' && node.type.name === type && node.attrs.title.trim()) {
    const rest = withoutEmptyLine(node.content)
    return { lead: null, leadPos: null, rest, spans: [{ pos: pos + 1, size: rest.size }] }
  }
  const parts = partsOf(block)
  const emptyTitle = !first && node.type.name === 'details' && !parts.lead.content.size
  return emptyTitle ? { ...parts, lead: null, leadPos: null } : parts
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
  if (node.type.name === nodeName(id)) return true
  const out = rebuild(tr.doc.type.schema, partsOf(block), id)
  return Boolean(out) && replaceBlock(tr, block, out, folded)
}

const replaceBlock = (tr, block, out, folded) =>
  replaceBlocks(tr, block.pos, block.pos + block.node.nodeSize, out, folded)

// A list type keeps the item and what is nested in it; another type takes it out of its
// list, staying in the list item that list is nested in.
function turnListItem(tr, block, id, folded) {
  const { node, pos } = block
  const $item = tr.doc.resolve(pos)
  if ($item.parent.type.name === id) return true
  const { schema } = tr.doc.type
  const holder = $item.node($item.depth - 1)
  const turn = (out) =>
    turnKept(tr, pos, isListItem(holder), (each) => replaceBlock(each, block, out, folded))
  if (LIST_ITEMS[id]) {
    const itemType = schema.nodes[LIST_ITEMS[id]]
    const item = node.type === itemType ? node : itemType.create(null, node.content)
    const inside = (at) => (at > pos && at < pos + node.nodeSize ? at - pos + 1 : null)
    return turn({ nodes: Fragment.from(schema.nodes[id].create(null, item)), map: inside })
  }
  if (!holdsBlocks(holder)) return false
  const out = rebuild(schema, partsOf(block), id)
  return Boolean(out) && turn(out)
}

// Runs `turn` on `tr`; `nested` in a list item, only when Markdown reads the result back the
// same, as it reads some blocks after a nested list there as part of an item.
const turnKept = (tr, pos, nested, turn) => (!nested || readsBack(tr, pos, turn)) && turn(tr)

// Whether the note's top-level block holding `pos` reads back from Markdown the same once
// `turn` runs, tried on a copy of `tr`. A toggle's open state is not kept in Markdown.
function readsBack(tr, pos, turn) {
  const trial = EditorState.create({ doc: tr.doc, selection: tr.selection }).tr
  if (!turn(trial)) return false
  const top = trial.doc.child(tr.doc.resolve(pos).index(0))
  const json = (node) =>
    JSON.stringify(node.toJSON(), (key, value) => (key === 'open' ? undefined : value))
  try {
    const markdown = codec.serialize({ type: 'doc', content: [top.toJSON()] })
    const back = trial.doc.type.schema.nodeFromJSON(codec.parse(markdown))
    back.check()
    return back.childCount === 1 && json(back.firstChild) === json(top)
  } catch {
    return false
  }
}

// `block`'s text (`lead`, a text block, or null when it starts with another block) and
// the blocks after it (`rest`), with `spans`, the old positions of the pieces of `rest`.
// - A callout's title and a toggle's summary are its text; a lone empty line after them is
//   no block.
// - A source block is no text, as its Markdown would be saved as such.
// - A text block is all text; another block, such as a list or table, is all rest.
function partsOf(block) {
  const { node, pos } = block
  const { paragraph } = node.type.schema.nodes
  const parts = (lead, leadPos, rest, restPos) => ({
    lead,
    leadPos,
    rest,
    spans: [{ pos: restPos, size: rest.size }],
  })
  if (node.isTextblock) return parts(node, pos, Fragment.empty, pos + node.nodeSize)
  if (!isListItem(node) && !WRAPPERS.has(node.type.name)) {
    return parts(null, null, Fragment.from(node), pos)
  }
  if (node.type.name === 'details') {
    const summary = node.child(0)
    const rest = withoutEmptyLine(node.child(1).content)
    return parts(paragraph.create(null, summary.content), pos + 1, rest, pos + summary.nodeSize + 2)
  }
  const title = node.type.name === 'callout' ? node.attrs.title.trim() : ''
  if (title) {
    const lead = titleLead(node.type.schema, title)
    return parts(lead, null, withoutEmptyLine(node.content), pos + 1)
  }
  const first = node.firstChild
  if (!first.isTextblock || first.attrs.source) return parts(null, null, node.content, pos + 1)
  return parts(first, pos + 1, node.content.cut(first.nodeSize), pos + first.nodeSize + 1)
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
  const { lead, leadPos, spans } = parts
  if (leadPos !== null && at > leadPos && at < leadPos + lead.nodeSize)
    return { lead: at - leadPos - 1 }
  let offset = 0
  for (const { pos, size } of spans) {
    if (pos !== null && at >= pos && at <= pos + size) return { rest: offset + at - pos }
    offset += size
  }
  return null
}

// The blocks `parts` become as `id`: `nodes`, `map` from an old position to an offset in
// them, and `finish`, steps run once they are in place at `start`. Null if it cannot be.
// - Text, heading, code or list: the lead becomes that block, the rest follows it.
// - Quote, callout or toggle: wraps the lead and the rest, with `attrs` when given.
function rebuild(schema, parts, id, attrs = null) {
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
        if (type.spec.code) writeAsText(tr, start + 1)
        if (lead.type !== type || (attrs && lead.attrs.level !== attrs.level)) {
          tr.setBlockType(start, start + tr.doc.nodeAt(start).nodeSize, type, attrs)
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
    const content = lead ? rest.addToStart(lead) : rest
    const wrapper = nodes[nodeName(id)].create(
      attrs,
      content.size ? content : nodes.paragraph.create(),
    )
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
      nodes: Fragment.from(nodes.details.create(attrs ?? { open: true }, [summary, body])),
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

// Puts `out.nodes` in place of the sibling blocks from `from` to `to`, list items' list
// split around them, then runs `out.finish`, joins lists that now touch and moves the
// selection along. A selection `out.map` cannot place goes to the start of the new blocks,
// and a folded heading in them that keeps its type stays folded.
function replaceBlocks(tr, from, to, out, folded) {
  const { anchor, head } = tr.selection
  const headings = folded
    .filter((at) => at >= from && at < to)
    .map((at) => ({ at, node: tr.doc.nodeAt(at) }))
  const split = splitAround(tr.doc, from, to, out.nodes)
  const { start } = split
  tr.replaceWith(split.from, split.to, split.nodes)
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
  const kept = headings.flatMap(({ at, node }) => {
    const moved = map(at + 1)
    if (moved === null) return []
    const $moved = tr.doc.resolve(moved)
    const same = $moved.depth > 0 && $moved.parent.sameMarkup(node)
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

// What replaces the sibling blocks from `from` to `to` with `nodes`: list items' list
// splits into the items before and after them, a numbered one keeping its numbers.
// `start` is where `nodes` begin.
function splitAround(doc, from, to, nodes) {
  const $from = doc.resolve(from)
  const list = $from.parent
  if (!LIST_ITEMS[list.type.name]) return { from, to, nodes, start: from }
  const listPos = $from.before()
  const before = list.content.cut(0, from - listPos - 1)
  const after = list.content.cut(to - listPos - 1)
  const attrs =
    list.type.name === 'orderedList'
      ? { ...list.attrs, start: (list.attrs.start ?? 1) + doc.resolve(to).index() }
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
