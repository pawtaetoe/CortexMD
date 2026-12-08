// Recorder first: react-dom must find its hook when it loads.
import './renderScope/recorder.js'
import { expect, it } from 'vitest'
import { INTERACTIONS, benchPages, measureInteractions } from './renderScope/appHarness.jsx'

// Render work per interaction on a 10,000-page vault (docs/05 §6): which components commit
// and React's render time, from the real App in jsdom. jsdom's DOM is far slower than a
// WebView's, so times show trends only; the WebView timings come from `e2e/interactions.mjs`.
const PAGES = Number(process.env.BENCH_UI_PAGES ?? 10_000)
// Components listed per row, most rendered first; `BENCH_UI_ALL=1` lists every one.
const SHOWN = process.env.BENCH_UI_ALL === '1' ? Infinity : 4

it(`measures render scope per interaction on ${PAGES} pages`, async () => {
  const results = await measureInteractions(benchPages(PAGES))
  const lines = [
    `${'Interaction'.padEnd(28)} ${'Commits'.padStart(7)} ${'Rendered'.padStart(8)} ${'Render'.padStart(10)}  Most rendered`,
  ]
  for (const { name, commits, components, renderMs } of results) {
    const rendered = [...components.values()].reduce((sum, count) => sum + count, 0)
    const top = [...components]
      .sort((a, b) => b[1] - a[1])
      .slice(0, SHOWN)
      .map(([component, count]) => `${component}×${count}`)
      .join(', ')
    lines.push(
      `${name.padEnd(28)} ${String(commits).padStart(7)} ${String(rendered).padStart(8)} ${`${renderMs.toFixed(1)} ms`.padStart(10)}  ${top}`,
    )
  }
  console.log(lines.join('\n'))
  expect(results.map((result) => result.name)).toEqual(INTERACTIONS.map(({ name }) => name))
})
