// Drops edge whitespace the parser strips, so it cannot drift over two saves:
// - both ends of a heading;
// - blank lines at both ends of a paragraph, left by a link definition;
// - the start of a list item's first paragraph;
// - the end of a bullet or task list's last line, however deeply nested;
// - the end of a task item's blocks, in a task list beside a bullet list;
// - in an ordered item (its own tokenizer trims each part), both ends of the
//   first paragraph and the start of its lines, the start of the next block,
//   and the end of its last line before any nested ordered list.
// Mirrors crates/md-codec/src/edge_whitespace.rs.

const ITEM_TYPES = new Set(['listItem', 'taskItem'])
const LAST_LINE_PARENTS = new Set(['listItem', 'taskItem', 'blockquote', 'callout'])

export function trimEdgeWhitespace(doc) {
  return trimNode(doc)
}

function trimNode(node) {
  if (!node.content) {
    return node
  }
  let content = node.content.map(trimNode).map(trimMixedTasks)
  if (node.type === 'heading') {
    content = trimEnd(trimStart(content))
  } else if (node.type === 'paragraph') {
    content = content.map(trimBlankLines)
  } else if (ITEM_TYPES.has(node.type)) {
    content = withTextblock(content, 0, 'paragraph', trimStart)
  } else if (node.type === 'orderedList') {
    content = content.map(trimOrderedItem)
  } else if (node.type === 'bulletList' || node.type === 'taskList') {
    content = withLast(content, trimLastLine)
  }
  return { ...node, content }
}

// Adjacent bullet and task lists are read as one, whose task items have their blocks trimmed.
function trimMixedTasks(node, index, siblings) {
  const beside = [siblings[index - 1], siblings[index + 1]]
  if (node.type !== 'taskList' || !beside.some((sibling) => sibling?.type === 'bulletList')) {
    return node
  }
  const items = node.content?.map((item) => (item.content?.length > 1 ? trimLastLine(item) : item))
  return { ...node, content: items }
}

function trimOrderedItem(item) {
  if (item.type !== 'listItem' || !item.content) {
    return item
  }
  let blocks = item.content
  if (blocks[0]?.type === 'paragraph' && blocks[0].content) {
    blocks = withTextblock(blocks, 0, 'paragraph', (text) => trimEnd(text).map(trimLineStarts))
    blocks = withTextblock(blocks, 1, 'paragraph', trimStart)
  }
  const last = blocks.findLastIndex((block) => block.type !== 'orderedList')
  if (last >= 0) {
    blocks = blocks.with(last, trimLastLine(blocks[last]))
  }
  return { ...item, content: blocks }
}

// Trims the end of the textblock that writes `node`'s last line.
function trimLastLine(node) {
  if (!node.content) {
    return node
  }
  if (node.type === 'paragraph' || node.type === 'heading') {
    return { ...node, content: trimEnd(node.content) }
  }
  if (LAST_LINE_PARENTS.has(node.type)) {
    return { ...node, content: withLast(node.content, trimLastLine) }
  }
  return node
}

function withLast(nodes, update) {
  return nodes.length ? nodes.with(-1, update(nodes.at(-1))) : nodes
}

function withTextblock(nodes, index, type, trim) {
  const node = nodes[index]
  if (node?.type !== type || !node.content) {
    return nodes
  }
  return nodes.with(index, { ...node, content: trim(node.content) })
}

function trimBlankLines(node, index, siblings) {
  if (node.type !== 'text') {
    return node
  }
  const text = index === 0 ? node.text.replace(/^(?:[ \t]*\n)+/, '') : node.text
  const isLast = index === siblings.length - 1
  return { ...node, text: isLast ? text.replace(/(?:\n[ \t]*)+$/, '') : text }
}

function trimLineStarts(node) {
  if (node.type !== 'text' || node.marks?.some(({ type }) => type === 'code')) {
    return node
  }
  return { ...node, text: node.text.replace(/\n[ \t]+/g, '\n') }
}

function trimStart(content) {
  const nodes = [...content]
  while (nodes[0]?.type === 'text') {
    const text = nodes[0].text.trimStart()
    if (text) {
      nodes[0] = { ...nodes[0], text }
      break
    }
    nodes.shift()
  }
  return nodes
}

function trimEnd(content) {
  const nodes = [...content]
  while (nodes.at(-1)?.type === 'text') {
    const text = nodes.at(-1).text.trimEnd()
    if (text) {
      nodes[nodes.length - 1] = { ...nodes.at(-1), text }
      break
    }
    nodes.pop()
  }
  return nodes
}
