// @vitest-environment jsdom
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { codec, loadCodecFrom } from '../codec.js'
import { LinkApi } from '../linkApi.js'
import { LinkIdentity } from '../linkIdentity.js'
import { LinkView } from '../LinkView.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true
loadCodecFrom(readFileSync(join(import.meta.dirname, '../codec/md_codec_bg.wasm')))

const LINK = 'trip-k7Hq2mXa9P'
const CAT = 'https://pics.example/cat.png'
const DOG = 'https://pics.example/dog.png'
const TRIP = `Before\n\n![A cat](${CAT}) and ![][dog]\n\n- ![Bad](javascript:alert(1)) ![Inline](data:image/png;base64,AA)\n\n[dog]: ${DOG}\n`
const OTHER = `![A cat](${CAT})\n`

let root, container, pages, saves, requests, ports, streams, level

class FakeEventSource {
  static CLOSED = 2
  readyState = 1
  listeners = {}
  constructor() {
    streams.push(this)
  }
  addEventListener(type, listener) {
    this.listeners[type] = listener
  }
  close() {}
}

const json = (status, body) => new Response(JSON.stringify(body), { status })

async function fetcher(url, init = {}) {
  const { pathname, searchParams } = new URL(url, 'https://notes.example.com')
  const path = searchParams.get('path')
  switch (pathname.replace(`/s/${LINK}/api/`, '')) {
    case 'tree':
      return json(200, {
        owner: 'Alice',
        level,
        rootPath: 'trip.md',
        pages: [
          { path: 'trip.md', title: 'Trip', icon: null, parent: null },
          { path: 'trip/other.md', title: 'Other', icon: null, parent: 'trip.md' },
        ],
      })
    case 'page':
      if (init.method === 'PUT') saves.push(init.body)
      return json(200, { path, text: pages[path], rev: 'r1' })
    default:
      return json(200, [])
  }
}

async function settle() {
  for (let i = 0; i < 5; i += 1) await act(async () => {})
}

async function open(as = 'read') {
  level = as
  const identity = new LinkIdentity(LINK, window.localStorage)
  await act(async () =>
    root.render(<LinkView api={new LinkApi(LINK, fetcher)} identity={identity} />),
  )
  await settle()
}

async function goTo(path) {
  await act(async () => {
    window.location.hash = path
    window.dispatchEvent(new HashChangeEvent('hashchange'))
  })
  await settle()
}

const button = (name) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent.trim() === name)
const press = (target) => act(async () => target.click())
const pictures = () => [...container.querySelectorAll('.web-picture')]
const frames = () => [...container.querySelectorAll('.web-picture iframe')]
const pressLoad = async () => {
  await press(button('Load images'))
  await loadFrames()
}

// The frames fetch their document, as a browser would, and are sent their address.
const loadFrames = () =>
  act(async () => {
    for (const frame of frames()) if (!frame.isLoaded) reload(frame)
  })

function reload(frame) {
  frame.isLoaded = true
  const postMessage = ({ address }, _target, [port]) => {
    requests.push(address)
    ports.set(address, port)
  }
  Object.defineProperty(frame, 'contentWindow', { value: { postMessage }, configurable: true })
  frame.dispatchEvent(new Event('load'))
}

// The frame showing `address` says `message`.
const say = (address, message) =>
  act(async () => {
    ports.get(address).postMessage(message)
    await new Promise((resolve) => setImmediate(resolve))
    await new Promise((resolve) => setImmediate(resolve))
  })
const LOADED = { state: 'loaded', width: 300, height: 200 }
const FAILED = { state: 'failed' }

beforeEach(() => {
  pages = { 'trip.md': TRIP, 'trip/other.md': OTHER }
  saves = []
  streams = []
  requests = []
  ports = new Map()
  vi.stubGlobal('EventSource', FakeEventSource)
  window.scrollTo = vi.fn()
  window.localStorage.clear()
  window.location.hash = ''
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe.each(['read', 'comment', 'write'])('web images on a %s link', (as) => {
  it('asks nothing of their websites before Load images, then frames each on its own', async () => {
    await open(as)
    expect(requests).toEqual([])
    expect(
      document.querySelectorAll('img, link, picture, iframe, [srcset], [style*="url"]'),
    ).toHaveLength(0)
    expect(container.textContent).toContain('2 images from other websites.')

    await pressLoad()
    expect(requests).toEqual([CAT, DOG])
    // The page itself names no other website: the frame's address is the server's own.
    expect(container.querySelector('img')).toBeNull()
    for (const frame of frames()) {
      expect(frame.getAttribute('src')).toBe('/s/_assets/picture')
      expect(frame.getAttribute('sandbox')).toBe('allow-scripts')
      expect(frame.referrerPolicy).toBe('no-referrer')
    }
    expect(pictures()).toHaveLength(2)
    expect(button('Load images')).toBeUndefined()
    // The words that replace the button take the focus.
    expect(document.activeElement.textContent).toContain('Showing images from other websites')
  })

  it('leaves the note as written, with nothing to save', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    await open(as)
    const before = container.querySelector('.note-content').editor.getJSON()
    await pressLoad()
    await say(CAT, LOADED)
    await say(DOG, FAILED)
    await act(async () => vi.advanceTimersByTimeAsync(60_000))
    const after = container.querySelector('.note-content').editor.getJSON()
    expect(after).toEqual(before)
    expect(codec.serialize(after)).toBe(TRIP)
    expect(saves).toEqual([])
    vi.useRealTimers()
  })
})

it('the choice is forgotten when another page opens, and on coming back', async () => {
  await open()
  await pressLoad()
  expect(requests).toHaveLength(2)

  await goTo('trip/other.md')
  expect(container.querySelector('h1').textContent).toBe('Other')
  // The same image as before, asked for again.
  expect(container.textContent).toContain('1 image from other websites.')
  expect(requests).toHaveLength(2)

  await goTo('trip.md')
  expect(container.querySelector('h1').textContent).toBe('Trip')
  expect(button('Load images')).toBeDefined()
  expect(pictures()).toHaveLength(0)
  expect(requests).toHaveLength(2)
})

it('an image added later waits for another press, and the ones shown stay', async () => {
  await open()
  await pressLoad()
  await say(CAT, LOADED)
  const [cat] = frames()

  pages['trip.md'] = TRIP.replace('Before', 'Before ![New](https://spy.example/x.png)')
  await act(async () =>
    streams[0].listeners.change({ data: JSON.stringify({ paths: ['trip.md'] }) }),
  )
  await settle()
  expect(container.textContent).toContain('1 more image from other websites.')
  expect(requests).toHaveLength(2)
  expect(frames()[0]).toBe(cat)

  await pressLoad()
  expect(requests).toEqual([CAT, DOG, 'https://spy.example/x.png'])
})

it('says it is loading, then shows the image named by its alt text', async () => {
  await open()
  await pressLoad()
  const [cat, dog] = pictures()
  expect(cat.getAttribute('aria-busy')).toBe('true')
  expect(cat.textContent).toBe('Loading A cat…')
  expect(dog.textContent).toBe('Loading Image from pics.example…')

  await say(CAT, LOADED)
  await say(DOG, LOADED)
  expect(cat.getAttribute('aria-busy')).toBe('false')
  expect(cat.getAttribute('role')).toBe('img')
  expect(cat.getAttribute('aria-label')).toBe('A cat')
  expect(dog.getAttribute('aria-label')).toBe('Image from pics.example')
  const frame = cat.querySelector('iframe')
  expect([frame.width, frame.height]).toEqual(['300', '200'])
  // The picture is read out once, and its frame takes no focus.
  expect(frame.getAttribute('aria-hidden')).toBe('true')
  expect(frame.tabIndex).toBe(-1)
})

it('a failed image says so and can be tried again', async () => {
  await open()
  await pressLoad()
  await say(CAT, FAILED)
  const [cat] = pictures()
  expect(cat.textContent).toContain('It couldn’t be loaded.')
  expect(container.querySelector('article [role="status"]').textContent).toBe(
    '1 image didn’t load.',
  )

  const retry = cat.querySelector('button')
  expect(retry.getAttribute('aria-label')).toBe('Try again to load A cat')
  await press(retry)
  await loadFrames()
  expect(document.activeElement).toBe(cat)
  expect(requests).toHaveLength(3)

  vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false)
  await say(CAT, FAILED)
  expect(cat.textContent).toContain('You’re offline.')
  expect(document.activeElement).toBe(cat.querySelector('button'))

  vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(true)
  await press(cat.querySelector('button'))
  await loadFrames()
  await say(CAT, LOADED)
  expect(container.querySelector('article [role="status"]').textContent).toBe('')
})

it('asks for http images over https, and never for one on a local network', async () => {
  pages['trip.md'] =
    '![Plain](http://pics.example/a.png)\n\n![Router](https://192.168.1.1/logo.png)\n'
  await open()
  await pressLoad()
  expect(requests).toEqual(['https://pics.example/a.png'])
  await say('https://pics.example/a.png', FAILED)
  const [plain, router] = pictures()
  expect(plain.textContent).toContain('may not offer a secure connection')
  expect(router.textContent).toContain('It’s on a local network, so it isn’t loaded.')
  expect(router.querySelector('button')).toBeNull()
})

it('a page without web images has no button', async () => {
  pages['trip.md'] = 'Just text, a [link](https://a.example) and ![Mine](pictures/a.png)\n'
  await open()
  expect(button('Load images')).toBeUndefined()
})

it('typing in the alt text of a shown image renames it and asks nothing again', async () => {
  await open('write')
  await pressLoad()
  await say(CAT, LOADED)
  await say(DOG, FAILED)
  const [frame] = frames()
  const { editor } = container.querySelector('.note-content')
  let at
  editor.state.doc.descendants((node, pos) => {
    if (node.isText && node.text.startsWith('![A cat]')) at = pos + '![A cat'.length
  })
  await act(async () => editor.commands.insertContentAt(at, 's'))
  await loadFrames()
  expect(frames()).toEqual([frame])
  expect(pictures()[0].getAttribute('aria-label')).toBe('A cats')
  expect(pictures()[1].textContent).toContain('Image from pics.example')
  expect(requests).toEqual([CAT, DOG])
})

it.each([
  ['nothing it knows', 'hello'],
  ['no size', { state: 'loaded' }],
  ['a size that isn’t one', { state: 'loaded', width: '1px;color:red', height: 2 }],
  ['no width', { state: 'loaded', width: 0, height: 2 }],
  ['a size past any image', { state: 'loaded', width: 100_001, height: 2 }],
])('a frame that says %s counts as failed', async (_, message) => {
  await open()
  await pressLoad()
  await say(CAT, message)
  expect(pictures()[0].textContent).toContain('It couldn’t be loaded.')
  expect(pictures()[0].querySelector('iframe')).toBeNull()
})

it('a frame that never answers counts as failed, and one that is loading does not', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  await open()
  await pressLoad()
  await say(CAT, { state: 'loading' })
  await act(async () => vi.advanceTimersByTimeAsync(5000))
  expect(pictures()[0].getAttribute('aria-busy')).toBe('true')
  expect(pictures()[1].textContent).toContain('It couldn’t be loaded.')
  vi.useRealTimers()
})

it('a frame that loads again, as one moved in the page does, is asked again', async () => {
  await open()
  await pressLoad()
  await say(CAT, LOADED)
  await act(async () => reload(frames()[0]))
  expect(requests).toEqual([CAT, DOG, CAT])
  await say(CAT, LOADED)
  expect(pictures()[0].className).toContain('is-loaded')
})
