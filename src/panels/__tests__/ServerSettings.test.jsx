// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  onSyncStatus,
  pairServer,
  serverInfo,
  serverStatus,
  setServer,
  syncNow,
} from '../../vault/vault.js'
import { ServerSettings } from '../ServerSettings.jsx'

vi.mock('../../vault/vault.js', () => ({
  onSyncStatus: vi.fn(async () => () => {}),
  pairServer: vi.fn(),
  serverInfo: vi.fn(),
  serverStatus: vi.fn(),
  setServer: vi.fn(),
  syncNow: vi.fn(),
  errorMessage: (error) => error?.message ?? 'Something went wrong. Try again.',
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const OFF = {
  enabled: false,
  url: null,
  user: null,
  deviceId: null,
  active: false,
  tokenSaved: true,
}
const URL = 'https://notes.example.com'
const UNPAIRED = { ...OFF, enabled: true, url: URL }
const PAIRED = { ...UNPAIRED, user: 'alice', deviceId: 'alice-laptop', active: true }
const NO_STATUS = { reach: null, lastSynced: null }

let root, container, onChange

async function mount(info, status = NO_STATUS) {
  serverInfo.mockResolvedValue(info)
  serverStatus.mockResolvedValue(status)
  await act(async () => root.render(<ServerSettings onChange={onChange} />))
}

beforeEach(() => {
  vi.clearAllMocks()
  onChange = vi.fn()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const radios = () => [
  ...container.querySelectorAll('[role="radiogroup"][aria-label="Server"] [role="radio"]'),
]
const button = (name) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent === name)
const input = (label) =>
  [...container.querySelectorAll('label')]
    .find((each) => each.textContent.startsWith(label))
    ?.querySelector('input')
const type = (element, value) =>
  act(() => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    setter.call(element, value)
    element.dispatchEvent(new Event('input', { bubbles: true }))
  })
const click = (element) =>
  act(async () => {
    element.click()
  })
const note = () => container.querySelector('[aria-live]').textContent

describe('ServerSettings', () => {
  it('starts off with no address and nothing to pair', async () => {
    await mount(OFF)
    expect(container.querySelector('h2').textContent).toBe('Server')
    expect(radios().map((radio) => radio.getAttribute('aria-checked'))).toEqual(['false', 'true'])
    expect(input('Address').value).toBe('')
    expect(input('Pairing code')).toBeUndefined()
    expect(button('Sync now')).toBeUndefined()
  })

  it('turns the server on at the typed address, then asks for a pairing code', async () => {
    await mount(OFF)
    type(input('Address'), ` ${URL} `)
    setServer.mockResolvedValue(UNPAIRED)
    await click(radios()[0])
    expect(setServer).toHaveBeenCalledWith(true, URL)
    expect(onChange).toHaveBeenCalledWith(UNPAIRED)
    expect(input('Pairing code')).toBeDefined()
    expect(button('Pair').disabled).toBe(true)
  })

  it('says why an address is refused, keeping it as typed', async () => {
    await mount(OFF)
    type(input('Address'), 'http://notes.example.com')
    setServer.mockRejectedValue({ code: 'PATH_INVALID', message: 'Use an https:// address.' })
    await click(radios()[0])
    expect(note()).toBe('Use an https:// address.')
    expect(input('Address').value).toBe('http://notes.example.com')
    expect(onChange).not.toHaveBeenCalled()
  })

  it('pairs with a code and a device name, then shows the server connected', async () => {
    await mount(UNPAIRED)
    type(input('Pairing code'), 'ABCDE-FGHIJ')
    type(input('This device’s name'), 'Laptop')
    pairServer.mockResolvedValue(PAIRED)
    serverStatus.mockResolvedValue({ reach: 'online', lastSynced: null })
    await click(button('Pair'))
    expect(pairServer).toHaveBeenCalledWith('ABCDE-FGHIJ', 'Laptop')
    expect(onChange).toHaveBeenCalledWith(PAIRED)
    expect(input('Pairing code')).toBeUndefined()
    expect(container.querySelector('[role="status"]').textContent).toBe('Connected as alice')
    expect(container.textContent).toContain('Not synced yet')
  })

  it('keeps the code when pairing fails, saying why', async () => {
    await mount(UNPAIRED)
    type(input('Pairing code'), 'WRONG')
    type(input('This device’s name'), 'Laptop')
    pairServer.mockRejectedValue({ code: 'NOT_FOUND', message: 'That pairing code isn’t valid.' })
    await click(button('Pair'))
    expect(note()).toBe('That pairing code isn’t valid.')
    expect(input('Pairing code').value).toBe('WRONG')
  })

  it('says when the server is offline or refuses the device, offering to pair again', async () => {
    await mount(PAIRED, { reach: 'offline', lastSynced: null })
    expect(container.querySelector('[role="status"]').textContent).toContain('Offline')
    expect(input('Pairing code')).toBeUndefined()
    act(() => root.unmount())
    root = createRoot(container)
    await mount(PAIRED, { reach: 'refused', lastSynced: null })
    expect(container.querySelector('[role="status"]').textContent).toContain('Pair it again')
    expect(input('Pairing code')).toBeDefined()
  })

  it('syncs now and shows when it last synced', async () => {
    await mount(PAIRED, { reach: 'online', lastSynced: null })
    syncNow.mockResolvedValue({ reach: 'online', lastSynced: 1_700_000_000 })
    serverStatus.mockResolvedValue({ reach: 'online', lastSynced: 1_700_000_000 })
    await click(button('Sync now'))
    expect(syncNow).toHaveBeenCalledOnce()
    expect(container.textContent).toContain('Last synced')
  })

  it('follows sync as it runs, and says when CortexMD needs updating', async () => {
    let tell
    onSyncStatus.mockImplementation(async (handler) => {
      tell = handler
      return () => {}
    })
    await mount(PAIRED, { reach: 'online', state: 'idle', lastSynced: null })
    await act(async () => tell({ reach: 'online', state: 'syncing', lastSynced: null }))
    expect(container.textContent).toContain('Syncing…')
    await act(async () => tell({ reach: 'online', state: 'updateRequired', lastSynced: null }))
    const status = container.querySelector('[role="status"]').textContent
    expect(status).toBe('Update CortexMD to keep syncing')
    expect(container.textContent).toContain('Not synced yet')
  })

  it('warns when pairing lasts only this session', async () => {
    await mount({ ...PAIRED, tokenSaved: false })
    expect(container.textContent).toContain('no credential store')
  })

  it('offers Retry when the settings can’t be read', async () => {
    serverInfo.mockRejectedValue({ message: 'Broken.' })
    await act(async () => root.render(<ServerSettings onChange={onChange} />))
    expect(container.querySelector('[role="alert"]').textContent).toContain('Broken.')
    serverInfo.mockResolvedValue(OFF)
    serverStatus.mockResolvedValue(NO_STATUS)
    await click(button('Retry'))
    expect(radios()).toHaveLength(2)
  })
})
