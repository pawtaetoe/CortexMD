// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  chooseVaultFolder,
  forgetVault,
  listVaults,
  openChosenVault,
  openKnownVault,
} from '../../vault.js'
import { VaultPanel } from '../VaultPanel.jsx'

vi.mock('../../vault.js', () => ({
  chooseVaultFolder: vi.fn(),
  openChosenVault: vi.fn(),
  listVaults: vi.fn(),
  openKnownVault: vi.fn(),
  forgetVault: vi.fn(),
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const VAULT = { name: 'CortexMD', root: '/home/me/CortexMD' }
const OPEN = { ...VAULT, open: true, unavailable: null }
const WORK = { name: 'Work', root: '/home/me/Work', open: false, unavailable: null }
const GONE = {
  name: 'Stick',
  root: '/media/me/Stick',
  open: false,
  unavailable: 'The folder is missing.',
}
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
  listVaults.mockResolvedValue([OPEN])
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
// The alert with something to say; empty ones wait to be read out.
const shownAlert = () => container.querySelector('[role="alert"]:not(.sr-only)')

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
    chooseVaultFolder.mockResolvedValue({
      status: 'confirm',
      name: 'Notes',
      folder: 'notes',
      notes: 12,
      more: true,
      network: false,
    })
    await mount()
    await click('Open another folder…')
    expect(container.textContent).toContain('Use “Notes” as your vault?')
    expect(container.textContent).toContain('12+ Markdown files')
    expect(onOpen).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(button('Use this folder'))
    await click('Use this folder')
    expect(onOpen).toHaveBeenCalled()
  })

  it('says one Markdown file when there is just one', async () => {
    chooseVaultFolder.mockResolvedValue({
      status: 'confirm',
      name: 'Notes',
      folder: 'notes',
      notes: 1,
      more: false,
      network: false,
    })
    await mount()
    await click('Open another folder…')
    expect(container.textContent).toContain('its 1 Markdown file as pages')
  })

  it('asks before making a new vault in an empty folder', async () => {
    chooseVaultFolder.mockResolvedValue({
      status: 'confirm',
      name: 'Fresh',
      folder: 'empty',
      network: false,
    })
    await mount()
    await click('Open another folder…')
    expect(container.textContent).toContain('Make a new vault in “Fresh”?')
    expect(onOpen).not.toHaveBeenCalled()
    expect(document.activeElement).toBe(button('Make vault'))
    await click('Make vault')
    expect(onOpen).toHaveBeenCalledWith(openChosenVault)
  })

  it('goes back to the list when a confirm is cancelled', async () => {
    chooseVaultFolder.mockResolvedValue({
      status: 'confirm',
      name: 'Fresh',
      folder: 'empty',
      network: false,
    })
    await mount()
    await click('Open another folder…')
    await click('Cancel')
    expect(onOpen).not.toHaveBeenCalled()
    expect(onClose).not.toHaveBeenCalled()
    expect(button('Open another folder…')).toBeTruthy()
  })

  it('closes on Cancel when no vault is open, as the list would be empty', async () => {
    chooseVaultFolder.mockResolvedValue({
      status: 'confirm',
      name: 'Fresh',
      folder: 'empty',
      network: false,
    })
    await mount({ vault: null, picking: true })
    await click('Cancel')
    expect(onClose).toHaveBeenCalled()
  })

  it('warns that a vault is on a network drive, with Cancel focused, but opens it anyway', async () => {
    chooseVaultFolder.mockResolvedValue({
      status: 'confirm',
      name: 'Shared',
      folder: 'vault',
      network: true,
    })
    await mount()
    await click('Open another folder…')
    expect(container.textContent).toContain('Open the vault “Shared”?')
    expect(container.textContent).toContain('“Shared” is on a network drive.')
    expect(document.activeElement).toBe(button('Cancel'))
    // Focused, Cancel reads the warning out too.
    expect(button('Cancel').getAttribute('aria-describedby')).toBe(
      button('Open anyway').getAttribute('aria-describedby'),
    )
    const described = button('Open anyway')
      .getAttribute('aria-describedby')
      .split(' ')
      .map((id) => document.getElementById(id).textContent)
    expect(described[0]).toBe('Open the vault “Shared”?')
    expect(described[1]).toContain('edits can be lost')
    await click('Open anyway')
    expect(onOpen).toHaveBeenCalledWith(openChosenVault)
  })

  it('warns that an empty folder or a folder of notes is on a network drive', async () => {
    chooseVaultFolder.mockResolvedValue({
      status: 'confirm',
      name: 'Fresh',
      folder: 'empty',
      network: true,
    })
    await mount()
    await click('Open another folder…')
    expect(container.textContent).toContain('Make a new vault in “Fresh”?')
    expect(container.textContent).toContain('“Fresh” is on a network drive.')
    expect(button('Make vault')).toBeUndefined()
    await click('Cancel')
    chooseVaultFolder.mockResolvedValue({
      status: 'confirm',
      name: 'Notes',
      folder: 'notes',
      notes: 3,
      more: false,
      network: true,
    })
    await click('Open another folder…')
    expect(container.textContent).toContain('“Notes” is on a network drive.')
    await click('Open anyway')
    expect(onOpen).toHaveBeenCalled()
  })

  it('says nothing about network drives for a local folder', async () => {
    chooseVaultFolder.mockResolvedValue({
      status: 'confirm',
      name: 'Notes',
      folder: 'notes',
      notes: 3,
      more: false,
      network: false,
    })
    await mount()
    await click('Open another folder…')
    expect(container.textContent).not.toContain('network drive')
    expect(button('Use this folder').getAttribute('aria-describedby')).not.toContain(' ')
  })

  it('says why a folder was refused and offers another pick', async () => {
    chooseVaultFolder.mockResolvedValue({
      status: 'refused',
      message: 'That folder holds a vault.',
    })
    await mount()
    await click('Open another folder…')
    expect(shownAlert().textContent).toBe('That folder holds a vault.')
    expect(button('Choose another folder…')).toBeTruthy()
  })

  it('shows a failed open and stays', async () => {
    chooseVaultFolder.mockResolvedValue({ status: 'ready', name: 'Work' })
    await mount()
    onOpen.mockRejectedValue(new Error('CortexMD can’t write to “Work”.'))
    await click('Open another folder…')
    expect(shownAlert().textContent).toContain('can’t write')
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

  it('lists the vaults opened, marking the open one', async () => {
    listVaults.mockResolvedValue([OPEN, WORK, GONE])
    await mount()
    const rows = [...container.querySelectorAll('li')]
    expect(rows.map((row) => row.querySelector('.truncate').textContent)).toEqual([
      'CortexMD',
      'Work',
      'Stick',
    ])
    expect(rows[0].querySelector('[aria-current="true"]').textContent).toContain('Open')
    // The open vault can't be removed; the rest can.
    expect(rows[0].querySelector('[data-forget]')).toBeNull()
    expect(rows[1].querySelector('[data-forget]').getAttribute('aria-label')).toBe(
      'Remove Work from the list',
    )
    // A missing folder says why and offers only Remove.
    expect(rows[2].textContent).toContain('Unavailable')
    expect(rows[2].textContent).toContain('The folder is missing.')
    expect(rows[2].querySelectorAll('button')).toHaveLength(1)
    expect(button('Remove')).toBe(rows[2].querySelector('[data-forget]'))
  })

  it('switches to a listed vault in one click', async () => {
    listVaults.mockResolvedValue([OPEN, WORK])
    await mount()
    const row = container.querySelectorAll('li')[1].querySelector('button')
    await act(async () => row.click())
    expect(container.textContent).toContain('Opening “Work”…')
    // The list stays, out of reach, so the panel keeps its size.
    expect(container.querySelector('ul').hasAttribute('inert')).toBe(true)
    const [openNext] = onOpen.mock.calls[0]
    openNext()
    expect(openKnownVault).toHaveBeenCalledWith('/home/me/Work')
  })

  it('says why a listed vault would not open, back on the list with Remove', async () => {
    listVaults.mockResolvedValue([OPEN, WORK])
    await mount()
    onOpen.mockRejectedValue(new Error('Couldn’t open “Work”. The folder is missing.'))
    listVaults.mockResolvedValue([OPEN, { ...WORK, unavailable: 'The folder is missing.' }])
    await act(async () => container.querySelectorAll('li')[1].querySelector('button').click())
    expect(shownAlert().textContent).toContain('The folder is missing.')
    expect(container.querySelector('ul').hasAttribute('inert')).toBe(false)
    const rows = container.querySelectorAll('li')
    expect(rows[1].textContent).toContain('Unavailable')
    expect(rows[1].querySelectorAll('button')).toHaveLength(1)
    expect(button('Open another folder…')).toBeTruthy()
  })

  it('opens at the size of the list last loaded', async () => {
    listVaults.mockResolvedValue([OPEN, WORK, GONE])
    await mount()
    act(() => root.render(null))
    listVaults.mockReturnValue(new Promise(() => {}))
    await mount()
    expect(container.querySelectorAll('li')).toHaveLength(3)
  })

  it('reads why a vault is unavailable with its Remove', async () => {
    listVaults.mockResolvedValue([OPEN, GONE])
    await mount()
    const remove = button('Remove')
    const reason = document.getElementById(remove.getAttribute('aria-describedby'))
    expect(reason.textContent).toBe('The folder is missing.')
  })

  it('removes a vault from the list, moving focus to the next Remove, then the add button', async () => {
    listVaults.mockResolvedValue([OPEN, WORK, GONE])
    forgetVault.mockResolvedValue()
    await mount()
    await act(async () =>
      container.querySelector('[aria-label="Remove Work from the list"]').click(),
    )
    expect(forgetVault).toHaveBeenCalledWith('/home/me/Work')
    expect(container.textContent).not.toContain('/home/me/Work')
    expect(document.activeElement).toBe(button('Remove'))
    // The last one leaves focus on adding a folder.
    await click('Remove')
    expect(document.activeElement).toBe(button('Open another folder…'))
    expect(container.querySelectorAll('li')).toHaveLength(1)
  })

  it('puts a vault back and says why when removing fails', async () => {
    listVaults.mockResolvedValue([OPEN, WORK])
    forgetVault.mockRejectedValue(new Error('CortexMD couldn’t write a file it needed.'))
    await mount()
    await act(async () => container.querySelector('[data-forget]').click())
    expect(shownAlert().textContent).toBe('CortexMD couldn’t write a file it needed.')
    expect(container.textContent).toContain('/home/me/Work')
  })

  it('shows the open vault when the list cannot load', async () => {
    listVaults.mockRejectedValue(new Error('CortexMD couldn’t read a file it needed.'))
    await mount()
    expect(container.querySelectorAll('li')).toHaveLength(1)
    expect(shownAlert().textContent).toContain('couldn’t read')
  })

  it('closes on Escape', async () => {
    await mount()
    const panel = container.querySelector('[role="dialog"]')
    act(() => panel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })))
    expect(onClose).toHaveBeenCalled()
  })
})
