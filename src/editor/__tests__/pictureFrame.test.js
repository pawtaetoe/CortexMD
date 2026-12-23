// @vitest-environment jsdom
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { beforeEach, expect, it, vi } from 'vitest'

// The server's document for one picture, whose script webPicture.js talks to.
const PICTURE = join(
  import.meta.dirname,
  '../../../crates/cortex-server/src/http/public/picture.html',
)
const [, script] = /<script[^>]*>([^]*)<\/script>/.exec(readFileSync(PICTURE, 'utf8'))
const CAT = 'https://pics.example/cat.png'
const PAGE = { name: 'the page around it' }
const ORIGIN = 'https://notes.example.com'

let listeners, port

// Runs the script as if in a frame of `parent`.
function open(parent) {
  const add = (_type, listener) => listeners.add(listener)
  const remove = (_type, listener) => listeners.delete(listener)
  const names = ['addEventListener', 'removeEventListener', 'parent', 'self', 'location']
  new Function(...names, script)(add, remove, parent, window, { origin: ORIGIN })
}

const send = (event) => {
  const message = { source: PAGE, origin: ORIGIN, data: { address: CAT }, ports: [port], ...event }
  for (const listener of [...listeners]) listener(message)
}
const image = () => document.querySelector('img')

beforeEach(() => {
  listeners = new Set()
  port = { postMessage: vi.fn() }
  document.body.replaceChildren()
})

it('shows the address the page around it sends, and tells it how that went', () => {
  open(PAGE)
  expect(image()).toBeNull()
  send()
  expect(image().src).toBe(CAT)
  expect(image().referrerPolicy).toBe('no-referrer')
  expect(port.postMessage).toHaveBeenLastCalledWith({ state: 'loading' })

  Object.defineProperties(image(), { naturalWidth: { value: 30 }, naturalHeight: { value: 20 } })
  image().dispatchEvent(new Event('load'))
  expect(port.postMessage).toHaveBeenLastCalledWith({ state: 'loaded', width: 30, height: 20 })
  image().dispatchEvent(new Event('error'))
  expect(port.postMessage).toHaveBeenLastCalledWith({ state: 'failed' })
})

it('gives a drawing without a size of its own the one browsers use', () => {
  open(PAGE)
  send()
  image().dispatchEvent(new Event('load'))
  expect(port.postMessage).toHaveBeenLastCalledWith({ state: 'loaded', width: 300, height: 150 })
})

it('takes one address only', () => {
  open(PAGE)
  send()
  send({ data: { address: 'https://spy.example/x.png' } })
  expect(document.querySelectorAll('img')).toHaveLength(1)
  expect(image().src).toBe(CAT)
})

it.each([
  ['another window', PAGE, { source: {} }],
  ['another origin', PAGE, { origin: 'https://spy.example' }],
  ['a window that opened it', window, { source: {} }],
  ['itself', window, { source: window }],
])('shows nothing for %s', (_, parent, event) => {
  open(parent)
  send(event)
  expect(image()).toBeNull()
  expect(port.postMessage).not.toHaveBeenCalled()
})
