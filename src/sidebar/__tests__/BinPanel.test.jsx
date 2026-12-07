// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { forgetBinned, listBin, restoreBinned } from '../../vault/vault.js'
import { BinPanel } from '../BinPanel.jsx'

vi.mock('../../vault/vault.js', () => ({
  listBin: vi.fn(),
  restoreBinned: vi.fn(),
  forgetBinned: vi.fn(),
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const ITEMS = [
  { id: 7, path: 'plans.md', title: 'Plans', subPages: 2, binnedAt: 1_765_000_000 },
  { id: 3, path: 'old.md', title: 'Old', subPages: 0, binnedAt: 1_764_000_000 },
]

let root, container, onRestored, onClose

async function mount(side) {
  onRestored = vi.fn()
  onClose = vi.fn()
  await act(async () =>
    root.render(
      <BinPanel
        anchor={{ left: 10, top: 700, bottom: 724 }}
        side={side}
        onRestored={onRestored}
        onClose={onClose}
      />,
    ),
  )
}

beforeEach(() => {
  listBin.mockResolvedValue(ITEMS)
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.clearAllMocks()
})

const button = (name) =>
  [...container.querySelectorAll('button')].find(
    (element) => (element.getAttribute('aria-label') ?? element.textContent.trim()) === name,
  )

describe('BinPanel', () => {
  it('lists binned pages with their sub-pages', async () => {
    await mount()
    const text = container.textContent
    expect(text).toContain('Plans')
    expect(text).toContain('With 2 sub-pages')
    expect(text).toContain('Old')
  })

  it('says so when the Bin is empty', async () => {
    listBin.mockResolvedValue([])
    await mount()
    expect(container.textContent).toContain('The Bin is empty')
  })

  it('restores a page and lists the Bin again', async () => {
    restoreBinned.mockResolvedValue('plans.md')
    await mount()
    listBin.mockResolvedValue(ITEMS.slice(1))
    await act(async () => button('Restore Plans').click())
    expect(restoreBinned).toHaveBeenCalledWith(7, undefined)
    expect(onRestored).toHaveBeenCalledWith('plans.md')
    expect(container.textContent).not.toContain('Plans')
  })

  it('lists, restores and deletes on its own side', async () => {
    restoreBinned.mockResolvedValue('server:plans.md')
    forgetBinned.mockResolvedValue(undefined)
    await mount('server')
    expect(listBin).toHaveBeenCalledWith('server')
    expect(container.querySelector('[role="dialog"]').getAttribute('aria-label')).toBe('Server Bin')
    await act(async () => button('Restore Plans').click())
    expect(restoreBinned).toHaveBeenCalledWith(7, 'server')
    expect(onRestored).toHaveBeenCalledWith('server:plans.md')
    act(() => button('Delete Old for good').click())
    await act(async () => button('Delete for good').click())
    expect(forgetBinned).toHaveBeenCalledWith(3, 'server')
  })

  it('deletes for good only after asking, with Keep focused', async () => {
    forgetBinned.mockResolvedValue(undefined)
    await mount()
    act(() => button('Delete Old for good').click())
    expect(forgetBinned).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(button('Keep'))
    await act(async () => button('Delete for good').click())
    expect(forgetBinned).toHaveBeenCalledWith(3, undefined)
  })

  it('keeps the page when the deletion is called off', async () => {
    await mount()
    act(() => button('Delete Old for good').click())
    act(() => button('Keep').click())
    expect(button('Delete for good')).toBeUndefined()
    expect(forgetBinned).not.toHaveBeenCalled()
  })

  it('shows a failed restore beside the page', async () => {
    restoreBinned.mockRejectedValue(new Error('disk full'))
    await mount()
    await act(async () => button('Restore Plans').click())
    expect(container.querySelector('[role="alert"]').textContent).toBe('disk full')
    expect(onRestored).not.toHaveBeenCalled()
  })

  it('leaves closing to its own button on a second click, and closes on a click elsewhere', async () => {
    const opener = document.body.appendChild(document.createElement('button'))
    onClose = vi.fn()
    await act(async () =>
      root.render(
        <BinPanel anchor={{ left: 0, top: 0, bottom: 0 }} opener={opener} onClose={onClose} />,
      ),
    )
    opener.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))
    expect(onClose).not.toHaveBeenCalled()
    document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }))
    expect(onClose).toHaveBeenCalledOnce()
    opener.remove()
  })

  it('keeps focus in the panel when Esc calls off a deletion, and after one', async () => {
    forgetBinned.mockResolvedValue(undefined)
    await mount()
    const panel = container.querySelector('[role="dialog"]')
    act(() => button('Delete Old for good').click())
    act(() =>
      document.activeElement.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
      ),
    )
    expect(document.activeElement).toBe(panel)
    expect(onClose).not.toHaveBeenCalled()
    act(() => button('Delete Old for good').click())
    listBin.mockResolvedValue(ITEMS.slice(0, 1))
    await act(async () => button('Delete for good').click())
    expect(document.activeElement).toBe(panel)
  })

  it('closes on Esc', async () => {
    await mount()
    const panel = container.querySelector('[role="dialog"]')
    act(() => panel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })))
    expect(onClose).toHaveBeenCalledOnce()
  })
})
