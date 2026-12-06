import { Editor } from '@tiptap/core'
import { expect, it } from 'vitest'
import { BlockKeys } from '../src/editor/extensions/blockKeys.js'
import { EmbedView } from '../src/editor/extensions/embedView.js'
import { HeadingFolds } from '../src/editor/extensions/headingFolds.js'
import { createExtensions } from '../src/editor/extensions/index.js'
import { MathEditing } from '../src/editor/extensions/math.js'
import { PageLinks } from '../src/editor/extensions/pageLinkView.js'
import { SlashMenu } from '../src/editor/extensions/slashMenu.js'
import { MarkdownCodec } from '../src/editor/markdownCodec.js'
import { longNote } from './longNote.js'

// The parse part of opening a 5,000-line note (docs/05 §6), through the app's codec, plus an
// editor built as NoteEditor builds it. `BENCH_BUDGET_FACTOR` scales the budget (CI: 3).
// - Only the parse is held to the open budget; it is not a full open, which needs a WebView.
// - jsdom's DOM is far slower than a WebView's, so editor timings are informational.
const LINES = 5000
const RUNS = 10
const OPEN_BUDGET_MS = 200

function budgetFactor() {
  const value = process.env.BENCH_BUDGET_FACTOR
  if (value === undefined) return 1
  const factor = Number(value)
  if (!Number.isFinite(factor) || factor < 1) {
    throw new Error(`BENCH_BUDGET_FACTOR must be a number of at least 1, not "${value}"`)
  }
  return factor
}

// Median of `RUNS` timed calls, after one untimed warm-up call.
function median(run) {
  run()
  const samples = []
  for (let index = 0; index < RUNS; index++) {
    const started = performance.now()
    run()
    samples.push(performance.now() - started)
  }
  return samples.sort((a, b) => a - b)[Math.floor(RUNS / 2)]
}

function openEditor(content) {
  const element = document.body.appendChild(document.createElement('div'))
  const editor = new Editor({
    element,
    extensions: [
      ...createExtensions(),
      SlashMenu,
      BlockKeys,
      HeadingFolds,
      MathEditing,
      EmbedView,
      PageLinks,
    ],
    content,
  })
  editor.destroy()
  element.remove()
}

it(`parses a ${LINES}-line note within budget`, () => {
  const factor = budgetFactor()
  const codec = new MarkdownCodec()
  const note = longNote(LINES)
  const doc = codec.parse(note)
  const rows = [
    [`Open ${LINES}-line note, parse part`, median(() => codec.parse(note)), OPEN_BUDGET_MS],
    ['Serialize (info)', median(() => codec.serialize(doc))],
    ['Create editor, jsdom (info)', median(() => openEditor(doc))],
    ['Parse + create editor, jsdom (info)', median(() => openEditor(codec.parse(note)))],
  ]

  if (factor !== 1) console.log(`Budgets scaled by ${factor}×.`)
  const lines = [
    `${'Measure'.padEnd(36)} ${'Result'.padStart(10)} ${'Budget'.padStart(10)}  Status`,
  ]
  for (const [measure, result, budget] of rows) {
    const limit = budget && budget * factor
    const status = !limit ? '' : result > limit ? 'OVER' : 'ok'
    const shown = limit ? `< ${limit.toFixed(1)} ms` : '—'
    lines.push(
      `${measure.padEnd(36)} ${`${result.toFixed(1)} ms`.padStart(10)} ${shown.padStart(10)}  ${status}`,
    )
  }
  console.log(lines.join('\n'))
  const [, parse] = rows[0]
  expect(parse).toBeLessThanOrEqual(OPEN_BUDGET_MS * factor)
})
