// marked's `emStrong` tokenizer, with one fix: a delimiter that closes emphasis inside this one,
// as in `**a *b*c d**`, counts for that one. Mirrors `em_strong` in md-codec's lexer/inline.rs.
export function emStrong(src, masked, prevChar = '') {
  const { inline, other } = this.rules
  const opening = inline.emStrongLDelim.exec(src)
  if (!opening?.slice(1, 5).some(Boolean)) return undefined
  if (opening[4] && other.unicodeAlphaNumeric.test(prevChar)) return undefined
  const nextChar = opening[1] || opening[3]
  if (nextChar && prevChar && !inline.punctuation.test(prevChar)) return undefined

  const [delimiter] = opening
  const size = [...delimiter].length - 1
  const closing = delimiter[0] === '*' ? inline.emStrongRDelimAst : inline.emStrongRDelimUnd
  const text = masked.slice(size - src.length)
  let open = size
  let skipped = 0
  closing.lastIndex = 0
  for (let match = closing.exec(text); match; match = closing.exec(text)) {
    const [whole, end1, end2, start1, start2, either1, either2] = match
    const run = end1 || end2 || start1 || start2 || either1 || either2
    if (!run) continue
    const { length } = run
    if (start1 || start2) {
      open += length
      continue
    }
    if ((either1 || either2) && open !== size + length && size % 3 && (size + length) % 3 === 0) {
      skipped += length
      continue
    }
    open -= length
    if (open > 0) continue
    const taken = Math.min(length, length + open + skipped)
    // The match starts with the character before its run.
    const raw = src.slice(0, size + match.index + [...whole][0].length + taken)
    const isEm = Math.min(size, taken) % 2 === 1
    const inner = isEm ? raw.slice(1, -1) : raw.slice(2, -2)
    const tokens = this.lexer.inlineTokens(inner)
    return { type: isEm ? 'em' : 'strong', raw, text: inner, tokens }
  }
  return undefined
}
