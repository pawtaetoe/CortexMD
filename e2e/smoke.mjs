// Desktop smoke test (docs/05 §5): drives the built debug app through tauri-driver on a
// throwaway home folder, so the app never sees the user's vault or settings.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { existsSync } from 'node:fs'
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises'
import { connect, createServer } from 'node:net'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { after, before, describe, it } from 'node:test'
import { setTimeout as sleep } from 'node:timers/promises'
import { Key, remote } from 'webdriverio'

const APP = path.resolve(import.meta.dirname, '../target/debug/cortexmd')
// One word the search index keeps whole. Typed text never doubles a letter, as
// WebKitWebDriver drops the second of two equal keys in a row.
const MARKER = 'zephyrsmoke'
const TITLE = 'Smoke test'
const WAIT_MS = 15_000

// A port nothing listens on, so the session can't reach another driver.
async function freePort() {
  const server = createServer()
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address()
  await new Promise((resolve) => server.close(resolve))
  return port
}

// Rejects in plain words when `driver` fails to start or stops early.
function driverFailure(driver) {
  return new Promise((_, reject) => {
    driver.once('error', (error) =>
      reject(
        error.code === 'ENOENT'
          ? new Error(
              'tauri-driver is not installed. Run `cargo install tauri-driver --locked` (docs/05 §5).',
            )
          : error,
      ),
    )
    driver.once('exit', () =>
      reject(new Error('tauri-driver stopped before it was ready. Its output above says why.')),
    )
  })
}

// Resolves once something listens on `port`, polling until `timeout` ms pass or `signal` aborts.
async function waitForPort(port, timeout, signal) {
  const end = Date.now() + timeout
  for (;;) {
    const open = await new Promise((resolve) => {
      const socket = connect(port, '127.0.0.1')
      socket.once('connect', () => {
        socket.end()
        resolve(true)
      })
      socket.once('error', () => resolve(false))
    })
    if (open) return
    if (Date.now() > end) throw new Error(`Nothing listened on port ${port} in ${timeout} ms`)
    await sleep(200, undefined, { signal })
  }
}

// Vault-relative paths of the notes holding `text`; `.cortex/` is the app's own.
async function notesWith(vault, text) {
  const files = await readdir(vault, { recursive: true })
  const notes = files.filter((file) => file.endsWith('.md') && !file.startsWith('.cortex'))
  const found = []
  for (const note of notes) {
    if ((await readFile(path.join(vault, note), 'utf8')).includes(text)) {
      found.push(note.split(path.sep).join('/'))
    }
  }
  return found
}

// Sends `signal` to every process in `group`; false once none is left.
function signalGroup(group, signal) {
  try {
    process.kill(-group, signal)
    return true
  } catch (error) {
    if (error.code === 'ESRCH') return false
    throw error
  }
}

// Stops `driver` and what it started (WebKitWebDriver, the app and its WebKit processes,
// all in its process group), forcing them after 5 s, and waits up to 10 s for all to exit.
async function stopDriver(driver) {
  if (!driver?.pid || !signalGroup(driver.pid, 'SIGTERM')) return
  const forceAt = Date.now() + 5_000
  const giveUpAt = forceAt + 5_000
  let forced = false
  while (signalGroup(driver.pid, 0)) {
    if (Date.now() > giveUpAt) {
      console.warn('The app or its driver was still running after SIGKILL.')
      return
    }
    if (!forced && Date.now() > forceAt) {
      forced = true
      signalGroup(driver.pid, 'SIGKILL')
    }
    await sleep(100)
  }
}

// Each step builds on the one before, as a person would use the app.
describe('desktop app', () => {
  let home
  let vault
  let driver
  let browser
  // The created page's vault-relative path, once on disk.
  let note
  let failed = false

  // A step that skips once an earlier one failed, so a broken state drives no more UI.
  const step = (name, run) =>
    it(name, async (t) => {
      if (failed) return t.skip('An earlier step failed')
      try {
        await run()
      } catch (error) {
        failed = true
        throw error
      }
    })

  // The first element matching XPath `xpath`, once displayed.
  const shown = async (xpath) => {
    const element = await browser.$(xpath)
    await element.waitForDisplayed({ timeout: WAIT_MS })
    return element
  }
  const waitForDisk = (check, message) =>
    browser.waitUntil(check, { timeout: WAIT_MS, timeoutMsg: message })

  before(async () => {
    home = await mkdtemp(path.join(tmpdir(), 'cortexmd-e2e-'))
    vault = path.join(home, 'CortexMD')
    await mkdir(vault)
    await writeFile(path.join(vault, 'home.md'), '---\ntitle: Home\n---\n\nPages go here.\n')
    // The app finds its vault and settings from these, so all of them point inside `home`.
    const env = {
      ...process.env,
      HOME: home,
      XDG_CONFIG_HOME: path.join(home, '.config'),
      XDG_DATA_HOME: path.join(home, '.local/share'),
      XDG_CACHE_HOME: path.join(home, '.cache'),
      XDG_STATE_HOME: path.join(home, '.local/state'),
    }
    // Free ports for tauri-driver and WebKitWebDriver, never a driver someone else started.
    const port = await freePort()
    const nativePort = await freePort()
    // Its own process group, so teardown can stop and wait for the app it starts too.
    driver = spawn('tauri-driver', ['--port', String(port), '--native-port', String(nativePort)], {
      env,
      stdio: ['ignore', 'inherit', 'inherit'],
      detached: true,
    })
    const polling = new AbortController()
    try {
      await Promise.race([waitForPort(port, WAIT_MS, polling.signal), driverFailure(driver)])
    } finally {
      polling.abort()
    }
    assert.equal(driver.exitCode, null, 'tauri-driver stopped before the session began')
    browser = await remote({
      hostname: '127.0.0.1',
      port,
      // Not 'warn': it logs every retry of an element React re-rendered.
      logLevel: 'error',
      capabilities: {
        'tauri:options': { application: APP },
        // WebKitWebDriver speaks classic WebDriver only.
        'wdio:enforceWebDriverClassic': true,
      },
    })
  })

  // Each cleanup runs even when the one before fails, so the run always exits.
  after(async () => {
    try {
      await browser?.deleteSession()
    } catch (error) {
      console.error(`Could not end the WebDriver session: ${error.message}`)
    }
    try {
      await stopDriver(driver)
    } finally {
      // A leftover temp folder is no failure of the app, so it only warns.
      try {
        if (home) await rm(home, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
      } catch (error) {
        console.warn(`Could not delete the temp folder ${home}: ${error.message}`)
      }
    }
  })

  step('opens the vault it was given', async () => {
    await shown('//*[@data-note-link="home.md"]')
  })

  step('creates a page and saves what is typed to disk', async () => {
    await (await shown('//nav//button[contains(., "New page")]')).click()
    const title = await shown('//input[@aria-label="Title"]')
    await title.setValue(TITLE)
    await browser.keys(Key.Enter)
    await browser.keys(`Typed by the ${MARKER} test.`)
    await waitForDisk(
      async () => (await notesWith(vault, MARKER)).length === 1,
      'The typed text never reached a note on disk',
    )
    ;[note] = await notesWith(vault, MARKER)
    assert.match(await readFile(path.join(vault, note), 'utf8'), new RegExp(`title: ${TITLE}`))
  })

  step('finds the page by searching', async () => {
    const search = await shown('//input[@aria-label="Search notes"]')
    await search.setValue(MARKER)
    await shown(`//ul[@aria-label="Search results"]//button[contains(., "${TITLE}")]`)
    // Select all and delete, so React sees the input change.
    await search.click()
    await browser.keys([Key.Ctrl, 'a'])
    await browser.keys(Key.Backspace)
    await shown('//*[@data-note-link="home.md"]')
  })

  // Before the move, as old versions stay under the old path (docs/03 §2).
  step('restores the earliest version', async () => {
    await (await shown('//button[normalize-space(.)="History"]')).click()
    await (await shown('//*[@role="option"][contains(., "Earliest kept version")]')).click()
    const restore = await shown('//button[normalize-space(.)="Restore this version"]')
    await restore.waitForEnabled({ timeout: WAIT_MS })
    await restore.click()
    // The page was created empty and untitled.
    await waitForDisk(
      async () => !(await readFile(path.join(vault, note), 'utf8')).includes(MARKER),
      'The earliest version never replaced the page on disk',
    )
    assert.match(await readFile(path.join(vault, note), 'utf8'), /title: Untitled/)
    const sheet = await browser.$('//*[@aria-labelledby="history-heading"]')
    await sheet.waitForExist({ reverse: true, timeout: WAIT_MS })
  })

  step('moves the page inside another page', async () => {
    await browser.keys([Key.Ctrl, 'k'])
    const palette = await shown('//input[@placeholder="Search notes or type a command"]')
    await palette.setValue('move page')
    await (await shown('//*[@role="option"][contains(., "Move page to")]')).click()
    const picker = await shown('//input[@aria-label="Note to move to"]')
    await picker.setValue('Home')
    await (await shown('//*[@role="option"][contains(., "Home")]')).click()
    const moved = `home/${path.posix.basename(note)}`
    await waitForDisk(
      () => existsSync(path.join(vault, moved)) && !existsSync(path.join(vault, note)),
      `The page never moved from ${note} to ${moved}`,
    )
    // The app reopens the page at its new path after the files move; acting sooner would
    // act on the old one.
    await shown('//nav[@aria-label="Breadcrumb"][starts-with(@title, "Home / ")]')
    note = moved
  })

  step('moves the page to the Bin', async () => {
    await (await shown('//button[@aria-label="Page options"]')).click()
    await (await shown('//*[@data-item][contains(., "Move to Bin")]')).click()
    await waitForDisk(
      () => !existsSync(path.join(vault, note)),
      `The binned page is still at ${note}`,
    )
    await (await shown('//nav//button[normalize-space(.)="Bin"]')).click()
    await shown('//*[@role="dialog"][@aria-label="Bin"]//p[contains(., "Untitled")]')
  })
})
