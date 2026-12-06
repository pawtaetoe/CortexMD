// @vitest-environment jsdom
import { StrictMode, act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { HistoryPanel } from '../HistoryPanel.jsx'

globalThis.IS_REACT_ACT_ENVIRONMENT = true
// jsdom has no layout, so scrolling into view is a no-op.
Element.prototype.scrollIntoView = () => {}

const HOUR = 3600
const now = Math.floor(Date.now() / 1000)
// Newest first: an agent replaced v2, which you saved; v1 is the earliest kept version.
const HISTORY = {
  current: 'v3',
  entries: [
    { hash: 'v2', replacedAt: now - HOUR, actor: 'agent', replacedBy: 'v3' },
    { hash: 'v1', replacedAt: now - 3 * HOUR, actor: 'human', replacedBy: 'v2' },
  ],
}
const HUNKS = {
  v2: [
    [
      { kind: 'same', text: 'Intro' },
      { kind: 'removed', text: 'Agent line' },
      { kind: 'added', text: 'My line' },
    ],
  ],
  v1: [],
}

let root, container, opener, props

const settle = () => act(async () => {})

async function mount(overrides = {}) {
  props = {
    title: 'Launch plan',
    loadHistory: vi.fn(async () => HISTORY),
    compare: vi.fn(async (hash) => HUNKS[hash]),
    restore: vi.fn(async () => {}),
    onClose: vi.fn(() => root.render(null)),
    ...overrides,
  }
  act(() => root.render(createElement(StrictMode, null, createElement(HistoryPanel, props))))
  await settle()
}

beforeEach(() => {
  opener = document.body.appendChild(document.createElement('button'))
  opener.focus()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  opener.remove()
})

const listbox = () => container.querySelector('[role="listbox"]')
const options = () => [...container.querySelectorAll('[role="option"]')]
const restoreButton = () =>
  [...container.querySelectorAll('button')].find((button) => /^Restor/.test(button.textContent))
const changes = () => container.querySelector('[aria-label="Changes"]').textContent

function press(target, key, init = {}) {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }),
    )
  })
}

describe('HistoryPanel', () => {
  it('lists earlier versions by who saved them, with the current version above', async () => {
    await mount()
    expect(container.querySelector('[role="dialog"]').textContent).toContain('Launch plan')
    expect(container.textContent).toContain('Current version')
    // An hour ago is "Yesterday" just after midnight.
    const day = '(Today|Yesterday), '
    expect(container.textContent).toMatch(new RegExp(`Current version${day}.*· Agent`))
    expect(options().map((option) => option.textContent)).toEqual([
      expect.stringMatching(new RegExp(`^${day}.*You$`)),
      expect.stringMatching(new RegExp(`^Before ${day}.*Earliest kept version$`)),
    ])
    expect(document.activeElement).toBe(listbox())
  })

  it('names another app as the author of its changes, and of a delete', async () => {
    const outside = {
      current: null,
      entries: [
        { hash: 'v2', replacedAt: now - HOUR, actor: 'outside', replacedBy: null },
        { hash: 'v1', replacedAt: now - 3 * HOUR, actor: 'outside', replacedBy: 'v2' },
      ],
    }
    await mount({ loadHistory: vi.fn(async () => outside) })
    expect(container.textContent).toContain('Another app deleted this note.')
    expect(options()[0].textContent).toMatch(/Another app$/)
  })

  it('loads the history again when another app changes the note', async () => {
    await mount()
    const newer = {
      current: 'v4',
      entries: [
        { hash: 'v3', replacedAt: now - 60, actor: 'outside', replacedBy: 'v4' },
        ...HISTORY.entries,
      ],
    }
    props.loadHistory.mockImplementation(async () => newer)
    props.compare.mockImplementation(async (hash) => HUNKS[hash] ?? [])
    act(() =>
      root.render(
        createElement(StrictMode, null, createElement(HistoryPanel, { ...props, changes: 1 })),
      ),
    )
    await settle()
    expect(container.textContent).toMatch(/Current version.*· Another app/)
    expect(options()).toHaveLength(3)
    expect(props.compare).toHaveBeenLastCalledWith('v3')
  })

  it('keeps focus in the panel when another app changes the note under a focused button', async () => {
    await mount()
    restoreButton().focus()
    props.compare.mockImplementation(() => new Promise(() => {}))
    act(() =>
      root.render(
        createElement(StrictMode, null, createElement(HistoryPanel, { ...props, changes: 1 })),
      ),
    )
    await settle()
    expect(restoreButton().disabled).toBe(true)
    expect(document.activeElement).toBe(listbox())
  })

  it('shows what restoring the selected version would change', async () => {
    await mount()
    expect(props.compare).toHaveBeenCalledWith('v2')
    expect(changes()).toContain('Removed: Agent line')
    expect(changes()).toContain('Added: My line')
    expect(restoreButton().disabled).toBe(false)
  })

  it('moves through versions with the arrow keys and loads each diff once', async () => {
    await mount()
    press(listbox(), 'ArrowDown')
    await settle()
    expect(options()[1].getAttribute('aria-selected')).toBe('true')
    expect(changes()).toContain('matches the note as it is now')
    // Nothing to restore when the version is the note as it is.
    expect(restoreButton().disabled).toBe(true)
    press(listbox(), 'Home')
    await settle()
    expect(props.compare.mock.calls.map(([hash]) => hash)).toEqual(['v2', 'v1'])
  })

  it('restores the selected version', async () => {
    await mount()
    act(() => restoreButton().click())
    await settle()
    expect(props.restore).toHaveBeenCalledWith(expect.objectContaining({ hash: 'v2' }))
  })

  it('reloads the history when the note changed underneath', async () => {
    const restore = vi.fn(async () => {
      throw { code: 'STALE_REV', message: 'stale' }
    })
    await mount({ restore })
    restoreButton().focus()
    act(() => restoreButton().click())
    await settle()
    expect(props.loadHistory.mock.calls.length).toBeGreaterThan(1)
    expect(container.querySelector('[role="alert"]').textContent).toMatch(/nothing was restored/)
    expect(options()).toHaveLength(2)
    // The reload never drops focus out of the panel.
    expect(document.activeElement).toBe(listbox())
  })

  it('keeps focus on Restore while it runs and after it fails', async () => {
    let fail
    const restore = vi.fn(
      () =>
        new Promise((_, reject) => {
          fail = () => reject({ code: 'INTERNAL', message: 'Disk full.' })
        }),
    )
    await mount({ restore })
    restoreButton().focus()
    act(() => restoreButton().click())
    expect(restoreButton().getAttribute('aria-disabled')).toBe('true')
    expect(restoreButton().disabled).toBe(false)
    expect(document.activeElement).toBe(restoreButton())
    // A second press while busy does nothing.
    act(() => restoreButton().click())
    expect(restore).toHaveBeenCalledOnce()
    await act(async () => fail())
    expect(document.activeElement).toBe(restoreButton())
  })

  it('offers to bring back a deleted note', async () => {
    await mount({ loadHistory: vi.fn(async () => ({ ...HISTORY, current: null })) })
    expect(container.textContent).toContain('This note was deleted.')
    expect(container.textContent).not.toContain('Current version')
    expect(container.textContent).toContain('Restoring a version brings it back.')
  })

  it('says why a restore failed', async () => {
    const restore = vi.fn(async () => {
      throw { code: 'INTERNAL', message: 'Disk full.' }
    })
    await mount({ restore })
    act(() => restoreButton().click())
    await settle()
    expect(container.querySelector('[role="alert"]').textContent).toBe(
      'Couldn’t restore. Disk full.',
    )
  })

  it('offers a retry when the history cannot load', async () => {
    // StrictMode loads twice on mount, so both mount-time loads fail.
    const loadHistory = vi
      .fn()
      .mockRejectedValueOnce({ message: 'Vault closed.' })
      .mockRejectedValueOnce({ message: 'Vault closed.' })
      .mockResolvedValue(HISTORY)
    await mount({ loadHistory })
    expect(container.textContent).toContain('Couldn’t load the history. Vault closed.')
    const retry = [...container.querySelectorAll('button')].find((b) => b.textContent === 'Retry')
    retry.focus()
    act(() => retry.click())
    await settle()
    expect(options()).toHaveLength(2)
    expect(document.activeElement).toBe(listbox())
  })

  it('makes the diff a Tab stop, so a long one scrolls by keyboard', async () => {
    await mount()
    const diff = container.querySelector('[aria-label="Changes"]')
    expect(diff.tabIndex).toBe(0)
    press(listbox(), 'Tab')
    expect(document.activeElement).toBe(diff)
  })

  it('explains an empty history', async () => {
    await mount({ loadHistory: vi.fn(async () => ({ current: 'v1', entries: [] })) })
    expect(container.textContent).toContain('No earlier versions yet')
    expect(restoreButton().disabled).toBe(true)
  })

  it('keeps Tab inside and closes on Esc, returning focus', async () => {
    await mount()
    const dialog = container.querySelector('[role="dialog"]')
    for (let step = 0; step < 4; step += 1) press(document.activeElement, 'Tab')
    expect(dialog.contains(document.activeElement)).toBe(true)
    press(document.activeElement, 'Escape')
    expect(props.onClose).toHaveBeenCalled()
    expect(document.activeElement).toBe(opener)
  })
})
