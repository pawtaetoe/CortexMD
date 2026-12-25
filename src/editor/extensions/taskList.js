import { TaskItem, TaskList } from '@tiptap/extension-list'
import { opensTable, tableColumns } from '../tableRows.js'
import { itemTokens } from './blockTokens.js'
import { FENCE_LINE, indentOf, startsItem, startsTable, stripIndent } from './itemLines.js'
import { renderItem } from './listItem.js'

const ITEM_LINE = /^(\s*)[-+*]\s+\[([ xX])\]\s+([^\n]*)$/
const TAB_WIDTH = 4

// `line` with its leading whitespace as spaces, `size` columns fewer.
const dedentLine = (line, size) =>
  line.replace(/^[ \t]*/, (whitespace) => {
    let columns = 0
    for (const character of whitespace) {
      columns += character === '\t' ? TAB_WIDTH - (columns % TAB_WIDTH) : 1
    }
    return ' '.repeat(Math.max(0, columns - size))
  })

// Lines after a code `fence`, back by its closing line's indent: code on a task's marker line
// is often set in under the text, not under the bullet.
function alignFencedLines(fence, lines) {
  const [run] = /^(?:`+|~+)/.exec(fence)
  const close = lines.find((line) => {
    const text = line.trim()
    return text.length >= run.length && text === run[0].repeat(text.length)
  })
  return close === undefined ? lines : lines.map((line) => stripIndent(line, indentOf(close)))
}

// The index past the lines from `start` nested in an item indented by `indent`.
function nestedEnd(lines, start, indent) {
  let end = start
  for (let index = start; index < lines.length; index += 1) {
    if (!lines[index].trim()) continue
    if (indentOf(lines[index]) <= indent) break
    end = index + 1
  }
  return end
}

function itemToken([, { length: indent }, mark, content], nested, lexer) {
  let lines = nested.map((line) => dedentLine(line, indent + 2))
  let text = content
  // A code fence on the marker line opens a block under an empty first line.
  if (FENCE_LINE.test(content)) {
    lines = [content, ...alignFencedLines(content, lines)]
    text = ''
  }
  // The probe knows no line above, so it takes any delimiter row for a table's.
  const inUnevenTable = (line, at) =>
    !/^\s*- /.test(line) &&
    tableColumns(line) !== null &&
    !opensTable(at ? lines[at - 1] : text, line)
  const end = lines.findIndex(
    (line, at) =>
      !line.trim() ||
      startsItem(lines, at) ||
      startsTable(line, lines[at + 1]) ||
      !(inUnevenTable(line, at) || lexer.isParagraphContinuation(line)),
  )
  const textLines = end < 0 ? lines : lines.slice(0, end)
  const blocks = lines.slice(textLines.length).join('\n')
  text = [text, ...textLines.map((line) => line.trimStart())].join('\n')
  return {
    type: 'taskItem',
    raw: '',
    checked: mark !== ' ',
    text,
    tokens: lexer.inline(text),
    nestedTokens: blocks.trim() ? itemTokens(lexer, blocks) : undefined,
  }
}

// Task list whose items may open with a code block or hold a table, which upstream reads as
// text.
export const CanonicalTaskList = TaskList.extend({
  markdownTokenizer: {
    ...TaskList.config.markdownTokenizer,
    tokenize(src, _tokens, lexer) {
      if (!/^\s*[-+*]\s+\[[ xX]\]\s/.test(src)) return undefined
      const lines = src.split('\n')
      const items = []
      let index = lines.findIndex((line) => line.trim())
      for (;;) {
        const match = ITEM_LINE.exec(lines[index] ?? '')
        if (!match) break
        const end = nestedEnd(lines, index + 1, match[1].length)
        items.push(itemToken(match, lines.slice(index + 1, end), lexer))
        index = end
      }
      if (!items.length) return undefined
      const raw = `${lines.slice(0, index).join('\n')}\n`.slice(0, src.length)
      return { type: 'taskList', raw, items }
    },
  },
})

export const CanonicalTaskItem = TaskItem.extend({
  renderMarkdown: (node, h) =>
    node.content ? renderItem(node, h, `- [${node.attrs?.checked ? 'x' : ' '}] `) : '',
})
