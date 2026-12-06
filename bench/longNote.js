// Canonical note bodies mixing the common block kinds, repeated in this order.
// No two lists touch, as a blank line alone would join them into one.
const BLOCKS = [
  ['## Weekly review'],
  [
    'Sync merged the conflict copies, and search now ranks titles first. See [[projects/cortexmd]] for the plan.',
  ],
  ['- Bump the version', '- Tag the commit', '  - Nested step', '- Publish the release'],
  ["Euler's identity is $e^{i\\pi} + 1 = 0$ in one line, with *emphasis* and **strong** text."],
  ['- [ ] Open task', '- [x] Finished task'],
  ['```js', 'const total = items.reduce((sum, item) => sum + item.price, 0)', '```'],
  ['会议记录：数据库索引和同步冲突。検索エンジンの週次レビュー。회의록과 주간 계획.'],
  ['> [!INFO] Heads up', '> The server keeps 90 days of merge bases.'],
  [
    '| Tool      | Purpose          |',
    '| --------- | ---------------- |',
    '| kb_search | Full-text search |',
    '| kb_read   | Read a note      |',
  ],
  ['1. Step one', '2. Step two', '3. Step three'],
  [
    '<details>',
    '<summary>Release checklist</summary>',
    '',
    'Check the `.cortex/` folder before tagging.',
    '',
    '</details>',
  ],
  ['---'],
]
const SOFT_BREAK = ['A paragraph with a soft line break', 'that continues the same paragraph.']
const FILLER = 'Closing paragraph.'

// A canonical note body of exactly `lines` lines (at least 1), the same on every call.
export function longNote(lines) {
  const out = []
  // Each block costs a blank line before it; the first one's is dropped at the end.
  let left = lines + 1
  for (let index = 0; left - BLOCKS[index % BLOCKS.length].length - 1 >= 2; index++) {
    const block = BLOCKS[index % BLOCKS.length]
    out.push('', ...block)
    left -= block.length + 1
  }
  // Fillers cost 2 lines, so an odd remainder takes one 3-line paragraph first.
  if (left % 2) {
    out.push('', ...SOFT_BREAK)
    left -= 3
  }
  for (; left > 0; left -= 2) out.push('', FILLER)
  return `${out.slice(1).join('\n')}\n`
}
