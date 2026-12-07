// @vitest-environment jsdom
import { StrictMode, act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { NotePicker } from '../NotePicker.jsx'

const listNotes = vi.fn()
const searchNotes = vi.fn()
vi.mock('../../../vault/vault.js', () => ({
  listNotes: () => listNotes(),
  searchNotes: (query) => searchNotes(query),
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true
Element.prototype.scrollIntoView = () => {}

const ANCHOR = { left: 10, top: 10, bottom: 34 }
let root, container, onPick, onClose

async function mount(props) {
  const picker = createElement(NotePicker, {
    anchor: ANCHOR,
    exclude: 'here.md',
    onPick,
    onClose,
    ...props,
  })
  await act(async () => root.render(createElement(StrictMode, null, picker)))
}

beforeEach(() => {
  vi.useFakeTimers()
  listNotes.mockReset().mockResolvedValue([
    { path: 'here.md', title: 'Here' },
    { path: 'plan.md', title: 'Plan' },
    { path: 'plan/steps.md', title: 'Steps' },
  ])
  searchNotes.mockReset().mockResolvedValue([])
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onPick = vi.fn()
  onClose = vi.fn()
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.useRealTimers()
})

const input = () => container.querySelector('input')
const titles = () =>
  [...container.querySelectorAll('[role="option"] span:first-child')].map(
    (span) => span.textContent,
  )
const notice = () => container.querySelector('[role="status"]').textContent

function press(key) {
  act(() => {
    input().dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))
  })
}

async function type(text) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  act(() => {
    setter.call(input(), text)
    input().dispatchEvent(new Event('input', { bubbles: true }))
  })
  await act(async () => vi.advanceTimersByTimeAsync(200))
}

describe('NotePicker for a page move', () => {
  it('offers Top level first and only the pages it allows', async () => {
    await mount({ allows: (path) => !path.startsWith('plan/'), topLevel: true })
    expect(titles()).toEqual(['Top level', 'Plan'])
    press('Enter')
    expect(onPick).toHaveBeenCalledWith(expect.objectContaining({ path: null }))

    await type('top')
    expect(titles()).toEqual(['Top level'])
  })
})

describe('NotePicker', () => {
  it('lists the other notes with their paths, focused on the search box', async () => {
    await mount()
    expect(document.activeElement).toBe(input())
    expect(titles()).toEqual(['Plan', 'Steps'])
    expect(container.querySelector('[aria-selected="true"]').textContent).toBe('Planplan')
  })

  it('picks the highlighted note with the arrows and Enter', async () => {
    await mount()
    press('ArrowDown')
    press('Enter')
    expect(onPick).toHaveBeenCalledWith(expect.objectContaining({ path: 'plan/steps.md' }))
  })

  it('searches what is typed, offering each note once', async () => {
    searchNotes.mockResolvedValue([
      { path: 'plan.md', title: 'Plan', snippet: '' },
      { path: 'plan.md', title: 'Plan', snippet: '', attachment: 'a.pdf' },
      { path: 'here.md', title: 'Here', snippet: '' },
    ])
    await mount()
    await type('pl')
    expect(searchNotes).toHaveBeenCalledWith('pl')
    expect(titles()).toEqual(['Plan'])
  })

  it('picks the top result once a search typed before Enter finishes', async () => {
    searchNotes.mockResolvedValue([{ path: 'plan/steps.md', title: 'Steps', snippet: '' }])
    await mount()
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    act(() => {
      setter.call(input(), 'st')
      input().dispatchEvent(new Event('input', { bubbles: true }))
    })
    press('Enter')
    expect(onPick).not.toHaveBeenCalled()
    await act(async () => vi.advanceTimersByTimeAsync(200))
    expect(onPick).toHaveBeenCalledWith(expect.objectContaining({ path: 'plan/steps.md' }))
  })

  it('says when nothing matches, and when there is no other note', async () => {
    await mount()
    await type('zzz')
    expect(titles()).toEqual([])
    expect(notice()).toBe('No notes match.')

    listNotes.mockResolvedValue([{ path: 'here.md', title: 'Here' }])
    act(() => root.unmount())
    root = createRoot(container)
    await mount()
    expect(notice()).toBe('There’s no other note yet.')
  })

  it('says when the notes could not load', async () => {
    listNotes.mockRejectedValue({ message: 'Disk gone.' })
    await mount()
    expect(notice()).toBe('Couldn’t load notes. Disk gone.')
  })

  it('closes on Esc and on a click elsewhere', async () => {
    await mount()
    press('Escape')
    expect(onClose).toHaveBeenCalledTimes(1)
    act(() => document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })))
    expect(onClose).toHaveBeenCalledTimes(2)
    expect(onPick).not.toHaveBeenCalled()
  })
})
