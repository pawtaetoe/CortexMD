// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { linkedFrom } from '../../../vault/vault.js'
import { LinkedFrom, SHOWN_LINKS, linkedFromAfterMoves } from '../LinkedFrom.jsx'

vi.mock('../../../vault/vault.js', () => ({ linkedFrom: vi.fn() }))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const LINKS = [
  { path: 'notes/alpha.md', title: 'Alpha', snippet: 'First [[plan]] here' },
  { path: 'zeta.md', title: 'Zeta', snippet: 'See [[plan|the plan]]' },
]
// A notes list holding `paths`; each call is a new one, as after a vault change.
const listing = (...paths) => new Map(paths.map((path) => [path, path]))

let root, container, onOpen, onLeave

async function mount(path = 'plan.md', titles = listing('plan.md'), vault = '/notes') {
  await act(async () =>
    root.render(
      <LinkedFrom root={vault} path={path} titles={titles} onOpen={onOpen} onLeave={onLeave} />,
    ),
  )
}

// The view remounted, as when a note opens.
function remount() {
  act(() => root.unmount())
  root = createRoot(container)
}

// Runs the focus hand-on, which waits for the next frame.
const nextFrame = () => act(() => new Promise((done) => requestAnimationFrame(done)))

beforeEach(() => {
  linkedFrom.mockResolvedValue(LINKS)
  onOpen = vi.fn()
  onLeave = vi.fn()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.clearAllMocks()
})

const toggle = () => container.querySelector('button[aria-expanded]')
const entries = () => [...container.querySelectorAll('li button')]
const texts = () => entries().map((entry) => entry.textContent)

describe('LinkedFrom', () => {
  it('lists the linking pages with a count, expanded, fading in', async () => {
    await mount()
    expect(linkedFrom).toHaveBeenCalledWith('plan.md')
    expect(toggle().textContent).toBe('▶Linked from2')
    expect(toggle().getAttribute('aria-expanded')).toBe('true')
    expect(texts()).toEqual(['AlphaFirst [[plan]] here', 'ZetaSee [[plan|the plan]]'])
    expect(container.querySelector('section').classList).toContain('view-enter')
  })

  it('shows nothing when no page links here', async () => {
    linkedFrom.mockResolvedValue([])
    await mount('lonely.md', listing('lonely.md'))
    expect(container.innerHTML).toBe('')
  })

  it('opens a linking page at its link to this one', async () => {
    await mount()
    act(() => entries()[1].click())
    expect(onOpen).toHaveBeenCalledWith(
      { path: 'zeta.md', title: 'Zeta' },
      { link: 'plan.md', snippet: 'See [[plan|the plan]]' },
    )
  })

  it('labels each linking page Server or Local while the Server side is open', async () => {
    linkedFrom.mockResolvedValue([
      { path: 'server:team/alpha.md', title: 'Alpha', snippet: 'See [[plan]]' },
      { path: 'zeta.md', title: 'Zeta', snippet: 'See [[plan]]' },
    ])
    await act(async () =>
      root.render(
        <LinkedFrom
          root="/notes"
          path="plan.md"
          titles={listing('plan.md')}
          labelSides
          onOpen={onOpen}
          onLeave={onLeave}
        />,
      ),
    )
    expect(texts()).toEqual(['Alpha, on ServerSee [[plan]]', 'Zeta, on LocalSee [[plan]]'])
  })

  it('collapses and expands from its caret', async () => {
    await mount()
    const list = document.getElementById(toggle().getAttribute('aria-controls'))
    act(() => toggle().click())
    expect(toggle().getAttribute('aria-expanded')).toBe('false')
    expect(list.hidden).toBe(true)
    act(() => toggle().click())
    expect(list.hidden).toBe(false)
  })

  it('keeps the old list while a refresh loads, then shows the new one', async () => {
    await mount()
    let resolve
    linkedFrom.mockReturnValue(new Promise((done) => (resolve = done)))
    await mount('plan.md', listing('plan.md'))
    expect(entries()).toHaveLength(2)
    await act(async () => resolve(LINKS.slice(1)))
    expect(texts()).toEqual(['ZetaSee [[plan|the plan]]'])
  })

  it('keeps the old list when a refresh fails', async () => {
    await mount()
    linkedFrom.mockRejectedValue(new Error('index busy'))
    await mount('plan.md', listing('plan.md'))
    expect(entries()).toHaveLength(2)
  })

  it('never shows another note’s links, nor a late answer for it', async () => {
    let resolve
    linkedFrom.mockReturnValueOnce(new Promise((done) => (resolve = done)))
    await mount('old.md', listing('old.md', 'new.md'))
    linkedFrom.mockResolvedValue([])
    await mount('new.md', listing('old.md', 'new.md'))
    await act(async () => resolve(LINKS))
    expect(container.innerHTML).toBe('')
  })

  it('keeps its list through a move of the page, and after it reopens at the new path', async () => {
    await mount('plan.md')
    // The move rewrote the links: the old path has none, and has left the notes list.
    linkedFrom.mockResolvedValue([])
    await mount('plan.md', listing('new/plan.md'))
    expect(entries()).toHaveLength(2)

    const moves = [
      { from: 'plan.md', to: 'new/plan.md' },
      { from: 'zeta.md', to: 'new/zeta.md' },
    ]
    linkedFromAfterMoves(moves)
    // The view remounts at the new path, its answer still on the way.
    remount()
    let resolve
    linkedFrom.mockReturnValue(new Promise((done) => (resolve = done)))
    await mount('new/plan.md', listing('new/plan.md'))
    expect(entries()).toHaveLength(2)
    act(() => entries()[1].click())
    expect(onOpen).toHaveBeenCalledWith(
      { path: 'new/zeta.md', title: 'Zeta' },
      { link: 'new/plan.md', snippet: 'See [[plan|the plan]]' },
    )
    await act(async () => resolve(LINKS.slice(0, 1)))
    expect(entries()).toHaveLength(1)
  })

  it('never shows another vault’s list for a page at the same path', async () => {
    await mount('plan.md', listing('plan.md'), '/notes')
    expect(entries()).toHaveLength(2)
    remount()
    let resolve
    linkedFrom.mockReturnValue(new Promise((done) => (resolve = done)))
    await mount('plan.md', listing('plan.md'), '/work')
    expect(container.innerHTML).toBe('')
    await act(async () => resolve(LINKS.slice(1)))
    expect(texts()).toEqual(['ZetaSee [[plan|the plan]]'])
  })

  it('shows the first entries of a long list, and the rest on request', async () => {
    const many = Array.from({ length: SHOWN_LINKS + 2 }, (_, at) => ({
      path: `p${String(at).padStart(3, '0')}.md`,
      title: `Page ${at}`,
      snippet: '[[plan]]',
    }))
    linkedFrom.mockResolvedValue(many)
    await mount('hub.md', listing('hub.md'))
    expect(toggle().textContent).toBe(`▶Linked from${SHOWN_LINKS + 2}`)
    expect(entries()).toHaveLength(SHOWN_LINKS)
    const more = container.querySelector('section > div > button')
    expect(more.textContent).toBe('Show 2 more')
    more.focus()
    act(() => more.click())
    await nextFrame()
    expect(entries()).toHaveLength(SHOWN_LINKS + 2)
    expect(container.querySelector('section > div > button')).toBeNull()
    expect(document.activeElement).toBe(entries()[SHOWN_LINKS])
  })

  it('hands focus to the next entry when the focused one leaves', async () => {
    await mount()
    entries()[0].focus()
    linkedFrom.mockResolvedValue(LINKS.slice(1))
    await mount('plan.md', listing('plan.md'))
    await nextFrame()
    expect(document.activeElement).toBe(entries()[0])
    expect(entries()[0].textContent).toBe('ZetaSee [[plan|the plan]]')
  })

  it('hands focus on when a frame comes before React would draw the new list', async () => {
    await mount()
    entries()[0].focus()
    // Frames run only when the test says, as under load.
    const frames = []
    const raf = vi.spyOn(window, 'requestAnimationFrame').mockImplementation((run) => {
      frames.push(run)
      return frames.length
    })
    let resolve
    linkedFrom.mockReturnValue(new Promise((done) => (resolve = done)))
    await mount('plan.md', listing('plan.md'))
    // The answer lands outside act, so nothing but the component draws it; a frame follows.
    globalThis.IS_REACT_ACT_ENVIRONMENT = false
    try {
      resolve(LINKS.slice(1))
      await Promise.resolve()
      await Promise.resolve()
      for (const run of frames.splice(0)) run()
    } finally {
      globalThis.IS_REACT_ACT_ENVIRONMENT = true
      raf.mockRestore()
    }
    expect(entries()).toHaveLength(1)
    expect(document.activeElement).toBe(entries()[0])
    expect(entries()[0].textContent).toBe('ZetaSee [[plan|the plan]]')
  })

  it('hands focus to the text when the whole list leaves', async () => {
    await mount()
    entries()[1].focus()
    linkedFrom.mockResolvedValue([])
    await mount('plan.md', listing('plan.md'))
    await nextFrame()
    expect(container.innerHTML).toBe('')
    expect(onLeave).toHaveBeenCalledTimes(1)
  })

  it('leaves focus alone when it is elsewhere', async () => {
    await mount()
    linkedFrom.mockResolvedValue([])
    await mount('plan.md', listing('plan.md'))
    await nextFrame()
    expect(onLeave).not.toHaveBeenCalled()
  })
})
