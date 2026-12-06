// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  chooseVaultFolder,
  listNotes,
  openChosenVault,
  reopenVault,
  showUnavailableFolder,
} from '../../vault.js'
import { VaultFailed } from '../VaultFailed.jsx'

vi.mock('../../vault.js', () => ({
  chooseVaultFolder: vi.fn(),
  listNotes: vi.fn(),
  openChosenVault: vi.fn(),
  readNote: vi.fn(),
  reopenVault: vi.fn(),
  showUnavailableFolder: vi.fn(),
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const FAILURE = {
  root: '/media/usb/Notes',
  name: 'Notes',
  reason:
    'The folder is missing. If it’s on a drive that isn’t connected, connect it and try again.',
  missing: true,
}
const OPENED = { root: '/media/usb/Notes', name: 'Notes', unavailable: null, readOnly: false }
let root, container, onOpened

async function mount(failure = FAILURE) {
  onOpened = vi.fn()
  await act(async () => root.render(<VaultFailed failure={failure} onOpened={onOpened} />))
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  listNotes.mockResolvedValue([])
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.clearAllMocks()
})

const button = (name) =>
  [...container.querySelectorAll('button')].find((element) => element.textContent.trim() === name)
const click = (name) => act(async () => button(name).click())
const alert = () => container.querySelector('[role="alert"]').textContent

describe('VaultFailed', () => {
  it('says which folder failed, where it is and why, with Try again focused', async () => {
    await mount()
    expect(container.querySelector('h1').textContent).toBe('Couldn’t open “Notes”')
    expect(container.textContent).toContain('/media/usb/Notes')
    expect(container.textContent).toContain('connect it and try again')
    expect(document.activeElement).toBe(button('Try again'))
    expect(alert()).toBe('')
  })

  it('opens the vault when Try again works', async () => {
    reopenVault.mockResolvedValue(OPENED)
    await mount()
    await click('Try again')
    expect(onOpened).toHaveBeenCalledWith({ info: OPENED, items: [], last: null })
  })

  it('stays and says why when Try again fails', async () => {
    reopenVault.mockRejectedValue(new Error('Still couldn’t open “Notes”. The folder is missing.'))
    await mount()
    await click('Try again')
    expect(onOpened).not.toHaveBeenCalled()
    expect(alert()).toContain('Still couldn’t open')
    expect(button('Try again')).toBeTruthy()
  })

  it('offers the file manager only for a folder that is there', async () => {
    await mount()
    expect(button('Show in file manager')).toBeUndefined()
    await mount({ ...FAILURE, missing: false })
    showUnavailableFolder.mockRejectedValue(new Error('Couldn’t open the file manager.'))
    await click('Show in file manager')
    expect(showUnavailableFolder).toHaveBeenCalled()
    expect(alert()).toBe('Couldn’t open the file manager.')
  })

  it('opens a folder chosen in the picker', async () => {
    chooseVaultFolder.mockResolvedValue({ status: 'ready', name: 'Work' })
    openChosenVault.mockResolvedValue({ ...OPENED, name: 'Work' })
    await mount()
    await click('Choose another folder…')
    expect(chooseVaultFolder).toHaveBeenCalled()
    expect(onOpened).toHaveBeenCalledWith(
      expect.objectContaining({ info: expect.objectContaining({ name: 'Work' }) }),
    )
  })

  it('closes the picker panel when the picker is cancelled, back on its button', async () => {
    chooseVaultFolder.mockResolvedValue(null)
    await mount()
    await click('Choose another folder…')
    expect(document.querySelector('[role="dialog"]')).toBeNull()
    expect(document.activeElement).toBe(button('Choose another folder…'))
    expect(button('Choose another folder…').getAttribute('aria-expanded')).toBe('false')
  })
})
