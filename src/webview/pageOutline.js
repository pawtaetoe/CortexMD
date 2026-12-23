// Fewer headings than this make no outline worth showing.
const MIN_HEADINGS = 2

// The page's top-level h2 and h3 headings that hold text, as `{ level, text, pos }` with
// `pos` the heading's position in `doc`, a ProseMirror document; none when fewer than two.
export function headingsOf(doc) {
  const headings = []
  doc.forEach((node, pos) => {
    if (node.type.name !== 'heading' || ![2, 3].includes(node.attrs.level)) return
    const text = node.textContent.trim()
    if (text) headings.push({ level: node.attrs.level, text, pos })
  })
  return headings.length < MIN_HEADINGS ? [] : headings
}

// Whether two outlines list the same headings, wherever they sit.
export function sameHeadings(one, other) {
  return (
    one.length === other.length &&
    one.every((each, i) => each.level === other[i].level && each.text === other[i].text)
  )
}
