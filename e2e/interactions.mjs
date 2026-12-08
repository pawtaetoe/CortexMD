// Interaction timings in the real WebView (docs/05 §6): the built debug app on a generated
// 10,000-page vault in a throwaway home folder, driven through tauri-driver. Each sample runs
// from the input event to the second animation frame after its change shows, so the frame
// with the change has been painted. Prints p50 and p95 per interaction against the budgets,
// and exits 1 when a p95 is over; skips, saying why, when the driver or app isn't there.
import { spawnSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { Key } from 'webdriverio'
import { vaultPages } from '../bench/vaultTree.js'
import { APP, startApp, stopDriver } from './driver.mjs'

const PAGES = Number(process.env.BENCH_UI_PAGES ?? 10_000)
const ROUNDS = Number(process.env.BENCH_UI_ROUNDS ?? 20)
// The first launch indexes the whole vault before it lists it.
const LAUNCH_MS = 120_000
const STEP_MS = 10_000
const BODY = Array.from(
  { length: 30 },
  (_, index) => `Paragraph ${index} with some words to select and format.`,
).join('\n\n')

function budgetFactor() {
  const value = process.env.BENCH_BUDGET_FACTOR
  if (value === undefined) return 1
  const factor = Number(value)
  if (!Number.isFinite(factor) || factor < 1) {
    throw new Error(`BENCH_BUDGET_FACTOR must be a number of at least 1, not "${value}"`)
  }
  return factor
}

// Why the WebView can't be driven here, or null when it can.
function missing() {
  const runs = (command) => !spawnSync(command, ['--help'], { stdio: 'ignore' }).error
  if (!runs('tauri-driver')) return 'tauri-driver is not installed (cargo install tauri-driver)'
  if (!runs('WebKitWebDriver')) return 'WebKitWebDriver is not installed (webkit2gtk-driver)'
  if (!existsSync(APP)) return 'the debug app is not built (yarn tauri build --debug --no-bundle)'
  if (!process.env.DISPLAY && !process.env.WAYLAND_DISPLAY)
    return 'no display (run it under xvfb-run -a)'
  return null
}

// Writes `pages` as notes under `vault`, each with its title and some paragraphs.
async function writeVault(vault, pages) {
  for (const page of pages) {
    const file = path.join(vault, page.path)
    await mkdir(path.dirname(file), { recursive: true })
    const icon = page.icon ? `icon: ${page.icon}\n` : ''
    await writeFile(file, `---\ntitle: ${page.title}\n${icon}---\n\n${BODY}\n`)
  }
}

// Installed in the page: `arm(type, until, arg, key)` times the next `type` event (of `key`,
// if given) to the second frame after `until(arg)` holds; the time lands in `result`.
function installTiming() {
  const until = {
    paint: () => true,
    shown: (selector) => document.querySelector(selector) !== null,
    gone: (selector) => document.querySelector(selector) === null,
    title: (title) => document.querySelector('input[aria-label="Title"]')?.value === title,
  }
  const timing = { result: null }
  timing.arm = (type, kind, arg, key) => {
    timing.result = null
    const start = (event) => {
      if (key && event.key !== key) return
      document.removeEventListener(type, start, true)
      const began = performance.now()
      const check = () =>
        until[kind](arg)
          ? requestAnimationFrame(() => {
              timing.result = performance.now() - began
            })
          : requestAnimationFrame(check)
      requestAnimationFrame(check)
    }
    document.addEventListener(type, start, true)
  }
  window.__cortexTiming = timing
}

const percentile = (samples, share) =>
  [...samples].sort((a, b) => a - b)[
    Math.min(samples.length - 1, Math.floor(samples.length * share))
  ]

async function run() {
  const reason = missing()
  if (reason) {
    console.log(`WebView timings skipped: ${reason}. The jsdom render scope above stands in.`)
    return true
  }
  const factor = budgetFactor()
  const home = await mkdtemp(path.join(tmpdir(), 'cortexmd-bench-ui-'))
  let driver = null
  let browser = null
  try {
    const pages = vaultPages(PAGES)
    console.log(`Writing ${PAGES} pages to ${home}…`)
    await writeVault(path.join(home, 'CortexMD'), pages)
    ;({ browser } = await startApp(home, (started) => {
      driver = started
    }))
    const top = pages.filter((page) => !page.path.includes('/'))
    const row = (page) => browser.$(`//nav//button[@data-note-link="${page.path}"]`)
    const shown = async (xpath, timeout = STEP_MS) => {
      const element = await browser.$(xpath)
      await element.waitForDisplayed({ timeout })
      return element
    }
    await (await row(top[0])).waitForDisplayed({ timeout: LAUNCH_MS })
    await browser.execute(installTiming)

    // Arms the timer, runs `act`, and resolves to the milliseconds it took.
    const time = async (event, kind, arg, act, key) => {
      await browser.execute(
        (...args) => window.__cortexTiming.arm(...args),
        event,
        kind,
        arg,
        key ?? null,
      )
      await act()
      let result = null
      await browser.waitUntil(
        async () => (result = await browser.execute(() => window.__cortexTiming.result)) !== null,
        { timeout: STEP_MS, interval: 20, timeoutMsg: `No paint after ${event} (${kind} ${arg})` },
      )
      return result
    }
    const gone = (selector) =>
      browser.waitUntil(
        () => browser.execute((s) => document.querySelector(s) === null, selector),
        { timeout: STEP_MS },
      )
    const editorEnd = async () => {
      await (await shown('//*[contains(@class, "note-content")]')).click()
      await browser.keys([Key.Ctrl, Key.End])
    }

    // Each `{ name, budget, setup?, sample(round) }`; `sample` resolves to one time.
    const interactions = [
      {
        name: 'Page switch (sidebar row)',
        budget: 100,
        sample: async (round) => {
          const page = top[(round % 2) + 1]
          return time('mousedown', 'title', page.title, async () => (await row(page)).click())
        },
      },
      {
        name: 'Tab switch',
        budget: 50,
        // A second tab, opened in the background with Ctrl+click.
        setup: async () => {
          await browser.performActions([
            { type: 'key', id: 'keys', actions: [{ type: 'keyDown', value: Key.Ctrl }] },
          ])
          await (await row(top[3])).click()
          await browser.releaseActions()
          await shown('//*[@role="tab"][@aria-selected="false"]')
        },
        sample: async () => {
          const tab = await shown('//*[@role="tab"][@aria-selected="false"]')
          const title = await tab.getAttribute('title')
          return time('mousedown', 'title', title, () => tab.click())
        },
      },
      {
        name: 'Command palette open',
        budget: 50,
        sample: async () => {
          const input = 'input[placeholder="Search notes or type a command"]'
          const took = await time(
            'keydown',
            'shown',
            input,
            () => browser.keys([Key.Ctrl, 'k']),
            'k',
          )
          await browser.keys(Key.Escape)
          await gone(input)
          return took
        },
      },
      {
        name: 'Page ⋯ menu open',
        budget: 50,
        sample: async () => {
          const button = await shown('//button[@aria-label="Page options"]')
          const took = await time('mousedown', 'shown', '[data-item]', () => button.click())
          await browser.keys(Key.Escape)
          await gone('[data-item]')
          return took
        },
      },
      {
        name: 'Slash menu open',
        budget: 50,
        setup: editorEnd,
        sample: async () => {
          await browser.keys(' ')
          const took = await time(
            'keydown',
            'shown',
            '[role="listbox"]',
            () => browser.keys('/'),
            '/',
          )
          await browser.keys(Key.Escape)
          await gone('[role="listbox"]')
          await browser.keys(Key.Backspace)
          return took
        },
      },
      {
        name: 'Sheet open (History)',
        budget: 50,
        sample: async () => {
          const button = await shown('//button[normalize-space(.)="History"]')
          const sheet = '[aria-labelledby="history-heading"]'
          const took = await time('mousedown', 'shown', sheet, () => button.click())
          await browser.keys(Key.Escape)
          await gone(sheet)
          return took
        },
      },
      {
        name: 'Selection change (toolbar)',
        budget: 16,
        setup: editorEnd,
        sample: async () => {
          const toolbar = '[role="toolbar"][aria-label="Format text"]'
          const took = await time(
            'keydown',
            'shown',
            toolbar,
            () => browser.keys([Key.Shift, Key.Home]),
            'Home',
          )
          await browser.keys(Key.End)
          await gone(toolbar)
          return took
        },
      },
      {
        name: 'Keystroke in the editor',
        budget: 16,
        setup: editorEnd,
        // Letters alternate: WebKitWebDriver drops the second of two equal keys in a row.
        sample: (round) => {
          const letter = round % 2 ? 'q' : 'w'
          return time('keydown', 'paint', null, () => browser.keys(letter), letter)
        },
      },
      {
        name: 'Sidebar expand / collapse',
        budget: 50,
        sample: async (round) => {
          const label = round % 2 ? 'Hide' : 'Show'
          const toggle = await shown(
            `//nav//button[starts-with(@aria-label, "${label} pages inside ${top[0].title}")]`,
          )
          return time('mousedown', 'paint', null, () => toggle.click())
        },
      },
    ]

    const rows = []
    for (const interaction of interactions) {
      await interaction.setup?.()
      const samples = []
      for (let round = 0; round < ROUNDS; round++) samples.push(await interaction.sample(round))
      rows.push({ ...interaction, p50: percentile(samples, 0.5), p95: percentile(samples, 0.95) })
    }

    if (factor !== 1) console.log(`Budgets scaled by ${factor}×.`)
    const lines = [
      `${'WebView, p50 / p95'.padEnd(28)} ${'p50'.padStart(9)} ${'p95'.padStart(9)} ${'Budget'.padStart(10)}  Status`,
    ]
    let within = true
    for (const { name, budget, p50, p95 } of rows) {
      const limit = budget * factor
      const over = p95 > limit
      if (over) within = false
      lines.push(
        `${name.padEnd(28)} ${`${p50.toFixed(1)} ms`.padStart(9)} ${`${p95.toFixed(1)} ms`.padStart(9)} ${`< ${limit} ms`.padStart(10)}  ${over ? 'OVER' : 'ok'}`,
      )
    }
    console.log(lines.join('\n'))
    return within
  } finally {
    try {
      await browser?.deleteSession()
    } catch (error) {
      console.error(`Could not end the WebDriver session: ${error.message}`)
    }
    try {
      await stopDriver(driver)
    } finally {
      try {
        await rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
      } catch (error) {
        console.warn(`Could not delete the temp folder ${home}: ${error.message}`)
      }
    }
  }
}

process.exitCode = (await run()) ? 0 : 1
