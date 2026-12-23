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

let root, container, pages, saves, requests, streams, level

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
const image = (address) =>
  [...container.querySelectorAll('.web-picture img')].find((each) => each.src === address)
const settleImage = (address, type) =>
  act(async () => image(address).dispatchEvent(new Event(type)))

beforeEach(() => {
  pages = { 'trip.md': TRIP, 'trip/other.md': OTHER }
  saves = []
  streams = []
  requests = []
  vi.stubGlobal('EventSource', FakeEventSource)
  // Every way a page gives an image an address, as a browser would ask for it at once.
  const src = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, 'src')
  vi.spyOn(HTMLImageElement.prototype, 'src', 'set').mockImplementation(function (address) {
    requests.push({ address, referrerPolicy: this.referrerPolicy })
    src.set.call(this, address)
  })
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
  it('asks nothing of their websites before Load images, then loads them without a referrer', async () => {
    await open(as)
    expect(requests).toEqual([])
    expect(
      document.querySelectorAll('img, link, picture, iframe, [srcset], [style*="url"]'),
    ).toHaveLength(0)
    expect(container.textContent).toContain('2 images from other websites.')

    await press(button('Load images'))
    expect(requests).toEqual([
      { address: CAT, referrerPolicy: 'no-referrer' },
      { address: DOG, referrerPolicy: 'no-referrer' },
    ])
    expect(pictures()).toHaveLength(2)
    expect(button('Load images')).toBeUndefined()
    // The words that replace the button take the focus.
    expect(document.activeElement.textContent).toContain('Showing images from other websites')
  })

  it('leaves the note as written, with nothing to save', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    await open(as)
    const before = container.querySelector('.note-content').editor.getJSON()
    await press(button('Load images'))
    await settleImage(CAT, 'load')
    await settleImage(DOG, 'error')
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
  await press(button('Load images'))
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
  await press(button('Load images'))
  await settleImage(CAT, 'load')
  const cat = image(CAT)

  pages['trip.md'] = TRIP.replace('Before', 'Before ![New](https://spy.example/x.png)')
  await act(async () =>
    streams[0].listeners.change({ data: JSON.stringify({ paths: ['trip.md'] }) }),
  )
  await settle()
  expect(container.textContent).toContain('1 more image from other websites.')
  expect(requests).toHaveLength(2)
  expect(image(CAT)).toBe(cat)

  await press(button('Load images'))
  expect(requests.map(({ address }) => address)).toEqual([CAT, DOG, 'https://spy.example/x.png'])
})

it('says it is loading, then shows the image named by its alt text', async () => {
  await open()
  await press(button('Load images'))
  const [cat, dog] = pictures()
  expect(cat.getAttribute('aria-busy')).toBe('true')
  expect(cat.textContent).toBe('Loading A cat…')
  expect(dog.textContent).toBe('Loading Image from pics.example…')

  await settleImage(CAT, 'load')
  await settleImage(DOG, 'load')
  expect(cat.getAttribute('aria-busy')).toBe('false')
  expect(cat.querySelector('img').alt).toBe('A cat')
  expect(dog.querySelector('img').alt).toBe('Image from pics.example')
})

it('a failed image says so and can be tried again', async () => {
  await open()
  await press(button('Load images'))
  await settleImage(CAT, 'error')
  const [cat] = pictures()
  expect(cat.textContent).toContain('It couldn’t be loaded.')
  expect(container.querySelector('article [role="status"]').textContent).toBe(
    '1 image didn’t load.',
  )

  const retry = cat.querySelector('button')
  expect(retry.getAttribute('aria-label')).toBe('Try again to load A cat')
  await press(retry)
  expect(document.activeElement).toBe(cat)
  expect(requests).toHaveLength(3)

  vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false)
  await settleImage(CAT, 'error')
  expect(cat.textContent).toContain('You’re offline.')
  expect(document.activeElement).toBe(cat.querySelector('button'))

  await press(cat.querySelector('button'))
  await settleImage(CAT, 'load')
  expect(container.querySelector('article [role="status"]').textContent).toBe('')
})

it('asks for http images over https, and never for one on a local network', async () => {
  pages['trip.md'] =
    '![Plain](http://pics.example/a.png)\n\n![Router](https://192.168.1.1/logo.png)\n'
  await open()
  await press(button('Load images'))
  expect(requests.map(({ address }) => address)).toEqual(['https://pics.example/a.png'])
  await settleImage('https://pics.example/a.png', 'error')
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
