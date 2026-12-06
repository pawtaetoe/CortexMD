// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { vaultInfo } from '../vault.js'
import { VaultSession } from '../VaultSession.jsx'

vi.mock('../vault.js', () => ({ vaultInfo: vi.fn() }))
vi.mock('../App.jsx', () => ({ App: ({ vault }) => <p data-app>{vault?.name ?? 'no vault'}</p> }))
vi.mock('../components/VaultFailed.jsx', () => ({
  VaultFailed: ({ failure }) => <p data-failed>{failure.reason}</p>,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
  vi.clearAllMocks()
})

const mount = () => act(async () => root.render(<VaultSession />))

describe('VaultSession', () => {
  it('shows the open vault', async () => {
    vaultInfo.mockResolvedValue({ status: 'open', root: '/home/me/Notes', name: 'Notes' })
    await mount()
    expect(container.querySelector('[data-app]').textContent).toBe('Notes')
  })

  it('shows only why the vault failed when none could open', async () => {
    vaultInfo.mockResolvedValue({ status: 'failed', name: 'Notes', reason: 'It is missing.' })
    await mount()
    expect(container.querySelector('[data-failed]').textContent).toBe('It is missing.')
    expect(container.querySelector('[data-app]')).toBeNull()
  })

  it('shows nothing until launch says which, then the app if it can’t tell', async () => {
    let answer
    vaultInfo.mockReturnValue(new Promise((_, reject) => (answer = reject)))
    await mount()
    expect(container.textContent).toBe('')
    await act(async () => answer(new Error('gone')))
    expect(container.querySelector('[data-app]').textContent).toBe('no vault')
  })
})
