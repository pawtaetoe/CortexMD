// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  chooseVaultFolder,
  forgetVault,
  listNotes,
  listVaults,
  openChosenVault,
  openKnownVault,
  reopenVault,
  showUnavailableFolder,
} from '../../vault.js'
import { VaultFailed } from '../VaultFailed.jsx'

vi.mock('../../vault.js', () => ({
  chooseVaultFolder: vi.fn(),
  forgetVault: vi.fn(),
  listNotes: vi.fn(),
  listVaults: vi.fn(),
  openChosenVault: vi.fn(),
  openKnownVault: vi.fn(),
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
const WORK = { root: '/home/me/Work', name: 'Work', open: false, unavailable: null }
const STICK = { root: '/media/me/Stick', name: 'Stick', open: false, unavailable: 'Gone.' }
let root, container, onOpened

async function mount(failure = FAILURE) {
  onOpened = vi.fn()
  await act(async () => root.render(<VaultFailed failure={failure} onOpened={onOpened} />))
}

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  listNotes.mockResolvedValue([])
  listVaults.mockResolvedValue([])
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
const rows = () => [...container.querySelectorAll('li')]

describe('VaultFailed', () => {
  it('shows no list when no other vault was opened before', async () => {
    await mount()
    expect(container.querySelector('ul')).toBeNull()
    expect(container.textContent).not.toContain('Vaults you opened before')
  })

  it('lists the other vaults opened before, unavailable ones with why', async () => {
    listVaults.mockResolvedValue([WORK, STICK])
    await mount()
    expect(container.textContent).toContain('Vaults you opened before')
    expect(rows().map((row) => row.querySelector('.truncate').textContent)).toEqual([
      'Work',
      'Stick',
    ])
    expect(rows()[1].textContent).toContain('Unavailable')
    expect(rows()[1].textContent).toContain('Gone.')
    expect(rows()[1].querySelectorAll('button')).toHaveLength(1)
  })

  it('opens a listed vault in one click', async () => {
    listVaults.mockResolvedValue([WORK])
    openKnownVault.mockResolvedValue({ ...OPENED, root: WORK.root, name: 'Work' })
    await mount()
    await act(async () => rows()[0].querySelector('button').click())
    expect(openKnownVault).toHaveBeenCalledWith('/home/me/Work')
    expect(onOpened).toHaveBeenCalledWith(
      expect.objectContaining({ info: expect.objectContaining({ name: 'Work' }) }),
    )
  })

  it('says why a listed vault would not open, and shows it as unavailable', async () => {
    listVaults.mockResolvedValue([WORK])
    let fail
    openKnownVault.mockReturnValue(new Promise((_, reject) => (fail = reject)))
    await mount()
    act(() => rows()[0].querySelector('button').click())
    expect(container.querySelector('[role="status"]').textContent).toBe('Opening “Work”…')
    expect(container.querySelector('ul').hasAttribute('inert')).toBe(true)
    listVaults.mockResolvedValue([{ ...WORK, unavailable: 'The folder is missing.' }])
    await act(async () => fail(new Error('Couldn’t open “Work”. The folder is missing.')))
    expect(onOpened).not.toHaveBeenCalled()
    expect(alert()).toBe('Couldn’t open “Work”. The folder is missing.')
    expect(rows()[0].textContent).toContain('Unavailable')
    expect(container.querySelector('ul').hasAttribute('inert')).toBe(false)
  })

  it('removes a listed vault, focus moving to Try again after the last', async () => {
    listVaults.mockResolvedValue([WORK])
    forgetVault.mockResolvedValue()
    await mount()
    const remove = container.querySelector('[data-forget]')
    remove.focus()
    expect(document.activeElement).toBe(remove)
    await act(async () => remove.click())
    expect(forgetVault).toHaveBeenCalledWith('/home/me/Work')
    expect(container.querySelector('ul')).toBeNull()
    expect(document.activeElement).toBe(button('Try again'))
  })

  it('says why a Remove failed over an older failure', async () => {
    listVaults.mockResolvedValue([WORK, STICK])
    openKnownVault.mockRejectedValue(new Error('Couldn’t open “Work”.'))
    forgetVault.mockRejectedValue(new Error('Couldn’t change the list.'))
    await mount()
    await act(async () => rows()[0].querySelector('button').click())
    expect(alert()).toBe('Couldn’t open “Work”.')
    await act(async () => rows()[1].querySelector('[data-forget]').click())
    expect(alert()).toBe('Couldn’t change the list.')
  })

  it('keeps the list out of reach while the picker opens a folder', async () => {
    listVaults.mockResolvedValue([WORK])
    chooseVaultFolder.mockResolvedValue({ status: 'ready', name: 'Other' })
    let fail
    openChosenVault.mockReturnValue(new Promise((_, reject) => (fail = reject)))
    await mount()
    await click('Choose another folder…')
    expect(container.querySelector('ul').hasAttribute('inert')).toBe(true)
    expect(button('Try again').getAttribute('aria-disabled')).toBe('true')
    await act(async () => rows()[0].querySelector('button').click())
    expect(openKnownVault).not.toHaveBeenCalled()
    await act(async () => fail(new Error('Couldn’t open “Other”.')))
    expect(container.querySelector('ul').hasAttribute('inert')).toBe(false)
  })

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
