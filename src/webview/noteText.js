// A page's file as the link API sends it, split as vault-core's `Envelope` splits it
// (crates/vault-core/src/notes/envelope.rs): frontmatter, body and the closing review block.
// Joining the three gives the file back byte for byte.

const FENCE = '---'
const REVIEW_START = '<!-- cortex-review:start -->'
const REVIEW_END = '<!-- cortex-review:end -->'
const ENTRY_OPEN = '### ['
const MODE_OPEN = ' (`mode: '
const DIFF_FENCE = '```diff'
const COMMENT_ID_LINE = /^<!-- cortex-comment:([A-Za-z0-9]{1,32}) -->$/

const lineText = (line) => line.replace(/[\r\n]+$/, '')

// `---` alone on a line; trailing spaces and tabs are allowed, as in `Envelope`.
const isFence = (line) => line.replace(/[ \t\r\n]+$/, '') === FENCE

export function splitNote(text) {
  const fence = frontmatterLength(text)
  const frontmatter = fence === null ? '' : text.slice(0, fence)
  const rest = text.slice(frontmatter.length)
  const start = reviewStart(rest)
  return start === null
    ? { frontmatter, body: rest, review: '' }
    : { frontmatter, body: rest.slice(0, start), review: rest.slice(start) }
}

export const joinNote = ({ frontmatter, body, review }) => `${frontmatter}${body}${review}`

// Length of the leading `---` block, its closing fence's line break included; null if none.
function frontmatterLength(text) {
  const lines = text.match(/[^\n]*\n|[^\n]+$/g) ?? []
  if (lines.length === 0 || !isFence(lines[0])) return null
  let offset = lines[0].length
  for (const line of lines.slice(1)) {
    offset += line.length
    if (isFence(line)) return offset
  }
  return null
}

// Start of a review block that begins a line and runs to the end of the file.
function reviewStart(text) {
  const start = text.lastIndexOf(REVIEW_START)
  if (start < 0) return null
  const atLineStart = start === 0 || text[start - 1] === '\n'
  const close = text.indexOf(REVIEW_END, start)
  if (close < 0) return null
  const closesFile = text.slice(close + REVIEW_END.length).trim() === ''
  return atLineStart && closesFile ? start : null
}

// `### [c1] “title” (`mode: …`)` as `{ id, title }`, or null.
function parseHeading(line) {
  if (!line.startsWith(ENTRY_OPEN)) return null
  const close = line.indexOf(']')
  if (close < 0) return null
  const id = line.slice(ENTRY_OPEN.length, close)
  if (!/^c\d+$/.test(id)) return null
  const rest = line.slice(close + 1).trim()
  const mode = rest.lastIndexOf(MODE_OPEN)
  return { id, title: (mode < 0 ? rest : rest.slice(0, mode)).trim() }
}

// `> **writer:** text` as `[writer, text]`, or null.
function speakerLine(line) {
  const match = /^> \*\*([^*]+?):\*\* ([^]*)$/.exec(line)
  return match ? [match[1], match[2]] : null
}

const posesAsWriter = (line) => line.startsWith('**') && line.includes(':**')

// A line written as `\<line> `, as typed: change with vault-core's `unescaped`.
function unescaped(line) {
  const typed = line.slice(1, -1)
  const escaped = line === `\\${typed} ` && posesAsWriter(typed) && !typed.endsWith(' ')
  return escaped ? typed : line
}

// Gives each comment with no id line the id vault-core's `derive_ids` gives it
// (crates/vault-core/src/notes/review.rs): change both together.
function deriveIds({ id: thread, comments }) {
  const taken = new Set(comments.map((comment) => comment.id))
  const says = comments.map(({ writer, written }) => {
    // A guest sees other link targets than the owner, so they are left out.
    const words = written.replace(/\[\[[^]*?\]\]/g, '[[]]')
    return `${thread}\n${writer}\n${words}`
  })
  comments.forEach((comment, at) => {
    if (comment.id) return
    let same = says.slice(0, at).filter((said) => said === says[at]).length
    while (taken.has((comment.id = derivedId(`${says[at]}\n${same}`)))) same += 1
    taken.add(comment.id)
  })
}

// 64-bit FNV-1a of `seed`.
function derivedId(seed) {
  let hash = 0xcbf29ce484222325n
  for (const byte of new TextEncoder().encode(seed)) {
    hash = BigInt.asUintN(64, (hash ^ BigInt(byte)) * 0x100000001b3n)
  }
  return `o${hash.toString(16).padStart(16, '0')}`
}

// The review block's open threads in file order, read as vault-core's `thread` reads them:
// `[{ id, title, comments: [{ id, writer, text }] }]`.
export function threadsOf(review) {
  const end = review.lastIndexOf(REVIEW_END)
  const lines = (end < 0 ? review : review.slice(0, end)).split('\n').map(lineText)
  const threads = []
  let thread = null
  let speaking = false
  let inDiff = false
  for (const line of lines) {
    const heading = parseHeading(line.trimEnd())
    if (heading) {
      thread = { ...heading, comments: [] }
      threads.push(thread)
      speaking = false
      inDiff = false
      continue
    }
    if (!thread) continue
    if (inDiff || line.trimEnd() === DIFF_FENCE) {
      inDiff = !inDiff || line.trimEnd() !== '```'
      speaking = false
      continue
    }
    const said = speakerLine(line)
    const more = line.startsWith('> ') ? line.slice(2) : line === '>' ? '' : null
    if (said) {
      thread.comments.push({ id: null, writer: said[0], text: said[1], written: said[1] })
      speaking = true
    } else if (more !== null && speaking) {
      const comment = thread.comments.at(-1)
      comment.text += `\n${unescaped(more)}`
      comment.written += `\n${more}`
    } else {
      const id = speaking && COMMENT_ID_LINE.exec(line.trimEnd())
      if (id) thread.comments.at(-1).id = id[1]
      speaking = false
    }
  }
  threads.forEach(deriveIds)
  return threads.map((thread) => ({
    ...thread,
    comments: thread.comments.map(({ id, writer, text }) => ({ id, writer, text })),
  }))
}
