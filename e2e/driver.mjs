// Starting and stopping the built debug app under tauri-driver on a throwaway home folder,
// for the desktop E2E test and the WebView benchmark (docs/05 §5, §6).
import { spawn } from 'node:child_process'
import { connect, createServer } from 'node:net'
import path from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { remote } from 'webdriverio'

export const APP = path.resolve(import.meta.dirname, '../target/debug/cortexmd')
export const WAIT_MS = 15_000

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

// The environment that points the app's vault and settings inside `home`.
function homeEnv(home) {
  return {
    ...process.env,
    HOME: home,
    XDG_CONFIG_HOME: path.join(home, '.config'),
    XDG_DATA_HOME: path.join(home, '.local/share'),
    XDG_CACHE_HOME: path.join(home, '.cache'),
    XDG_STATE_HOME: path.join(home, '.local/state'),
  }
}

// Starts tauri-driver on free ports with the app's vault and settings inside `home`, and
// opens a WebDriver session on the app. Resolves to `{ driver, browser }`; on a failure
// the driver started is on `onDriver(driver)` already, so the caller can stop it.
export async function startApp(home, onDriver) {
  // Free ports for tauri-driver and WebKitWebDriver, never a driver someone else started.
  const port = await freePort()
  const nativePort = await freePort()
  // Its own process group, so teardown can stop and wait for the app it starts too.
  const driver = spawn(
    'tauri-driver',
    ['--port', String(port), '--native-port', String(nativePort)],
    { env: homeEnv(home), stdio: ['ignore', 'inherit', 'inherit'], detached: true },
  )
  onDriver(driver)
  const polling = new AbortController()
  try {
    await Promise.race([waitForPort(port, WAIT_MS, polling.signal), driverFailure(driver)])
  } finally {
    polling.abort()
  }
  if (driver.exitCode !== null) throw new Error('tauri-driver stopped before the session began')
  const browser = await remote({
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
  return { driver, browser }
}

// Stops `driver` and what it started (WebKitWebDriver, the app and its WebKit processes,
// all in its process group), forcing them after 5 s, and waits up to 10 s for all to exit.
export async function stopDriver(driver) {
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
