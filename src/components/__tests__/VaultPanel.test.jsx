// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { chooseVaultFolder, openChosenVault } from '../../vault.js'
import { VaultPanel } from '../VaultPanel.jsx'

vi.mock('../../vault.js', () => ({
  chooseVaultFolder: vi.fn(),
  openChosenVault: vi.fn(),
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const VAULT = { name: 'CortexMD', root: '/home/me/CortexMD' }
let root, container, onOpen, onClose

async function mount(props = {}) {
  onOpen = vi.fn(async () => {})
  onClose = vi.fn()
  await act(async () =>
    root.render(
      <VaultPanel
        vault={VAULT}
        anchor={{ left: 10, top: 10, bottom: 34 }}
        onOpen={onOpen}
        onClose={onClose}
        {...props}
      />,
    ),
  )
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.clearAllMocks()
})

const button = (name) =>
  [...container.querySelectorAll('button')].find((element) => element.textContent.trim() === name)
const click = (name) => act(async () => button(name).click())

describe('VaultPanel', () => {
  it('shows the open vault and opens a folder that is ready at once', async () => {
    chooseVaultFolder.mockResolvedValue({ status: 'ready', name: 'Work' })
    await mount()
    expect(container.textContent).toContain('/home/me/CortexMD')
    await click('Open another folder…')
    expect(onOpen).toHaveBeenCalledWith(openChosenVault)
    expect(container.textContent).toContain('Opening “Work”…')
  })

  it('asks before taking in a folder of notes, with how many', async () => {
    chooseVaultFolder.mockResolvedValue({ status: 'confirm', name: 'Notes', notes: 12, more: true })
    await mount()
    await click('Open another folder…')
    expect(container.textContent).toContain('Use “Notes” as your vault?')
    expect(container.textContent).toContain('12+ Markdown files')
    expect(onOpen).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(button('Use this folder'))
    await click('Use this folder')
    expect(onOpen).toHaveBeenCalled()
  })

  it('says why a folder was refused and offers another pick', async () => {
    chooseVaultFolder.mockResolvedValue({
      status: 'refused',
      message: 'That folder holds a vault.',
    })
    await mount()
    await click('Open another folder…')
    expect(container.querySelector('[role="alert"]').textContent).toBe('That folder holds a vault.')
    expect(button('Choose another folder…')).toBeTruthy()
  })

  it('shows a failed open and stays', async () => {
    chooseVaultFolder.mockResolvedValue({ status: 'ready', name: 'Work' })
    await mount()
    onOpen.mockRejectedValue(new Error('CortexMD can’t write to “Work”.'))
    await click('Open another folder…')
    expect(container.querySelector('[role="alert"]').textContent).toContain('can’t write')
  })

  it('opens the picker straight away when asked, and does nothing on cancel', async () => {
    chooseVaultFolder.mockResolvedValue(null)
    await mount({ picking: true })
    expect(chooseVaultFolder).toHaveBeenCalledTimes(1)
    expect(button('Open another folder…')).toBeTruthy()
    expect(onOpen).not.toHaveBeenCalled()
  })

  it('keeps the open folder when it is picked again', async () => {
    chooseVaultFolder.mockResolvedValue({ status: 'current', name: 'CortexMD' })
    const onCurrent = vi.fn()
    await mount({ onCurrent })
    await click('Open another folder…')
    expect(onCurrent).toHaveBeenCalled()
    expect(container.querySelector('[role="status"]').textContent).toBe(
      '“CortexMD” is already open.',
    )
  })

  it('opens nothing picked after it closed', async () => {
    let pick
    chooseVaultFolder.mockReturnValue(new Promise((resolve) => (pick = resolve)))
    await mount({ picking: true })
    act(() => root.render(null))
    await act(async () => pick({ status: 'ready', name: 'Work' }))
    expect(onOpen).not.toHaveBeenCalled()
  })

  it('closes on Escape', async () => {
    await mount()
    const panel = container.querySelector('[role="dialog"]')
    act(() => panel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })))
    expect(onClose).toHaveBeenCalled()
  })
})
