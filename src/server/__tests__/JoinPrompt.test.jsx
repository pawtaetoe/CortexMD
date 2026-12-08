// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { serverInfo } from '../../vault/vault.js'
import { joinServer, onJoinLink, takeJoinLink } from '../account.js'
import { JoinPrompt } from '../JoinPrompt.jsx'

vi.mock('../account.js', () => ({
  joinServer: vi.fn(),
  onJoinLink: vi.fn(),
  takeJoinLink: vi.fn(),
}))
vi.mock('../../vault/vault.js', () => ({
  serverInfo: vi.fn(),
  errorMessage: (error) => error?.message ?? 'Something went wrong. Try again.',
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const LINK = { server: 'https://team.example.com', host: 'team.example.com', code: 'C0DE' }
const HOME = { enabled: true, url: 'https://home.example.com', deviceId: 'laptop' }

let root, container, props, arrive

beforeEach(() => {
  vi.clearAllMocks()
  onJoinLink.mockImplementation(async (handler) => {
    arrive = handler
    return () => {}
  })
  serverInfo.mockResolvedValue(HOME)
  props = { onJoined: vi.fn(), onNews: vi.fn(), onProblem: vi.fn() }
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const mount = () => act(async () => root.render(<JoinPrompt {...props} />))
const sheet = () => document.querySelector('[role="alertdialog"]')
const type = (element, value) =>
  act(() => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    setter.call(element, value)
    element.dispatchEvent(new Event('input', { bubbles: true }))
  })

describe('JoinPrompt', () => {
  it('shows nothing without a link', async () => {
    takeJoinLink.mockResolvedValue(null)
    await mount()
    expect(sheet()).toBeNull()
  })

  it('asks before joining a link that opened the app, warning it leaves the current server', async () => {
    takeJoinLink.mockResolvedValue(LINK)
    await mount()
    expect(sheet().textContent).toContain('Join team.example.com?')
    expect(sheet().textContent).toContain('stops syncing with home.example.com')
    expect(joinServer).not.toHaveBeenCalled()
    const after = { ...HOME, url: LINK.server }
    joinServer.mockResolvedValue(after)
    await type(sheet().querySelector('input'), 'Laptop')
    await act(async () => sheet().requestSubmit())
    expect(joinServer).toHaveBeenCalledWith(LINK.server, 'C0DE', 'Laptop')
    expect(props.onJoined).toHaveBeenCalledWith(after)
    expect(props.onNews).toHaveBeenCalledWith(
      'Joined team.example.com. Its pages show under Server.',
    )
    expect(sheet()).toBeNull()
  })

  it('takes a link arriving while the app runs', async () => {
    takeJoinLink.mockResolvedValue(null)
    await mount()
    takeJoinLink.mockResolvedValue(LINK)
    await act(async () => arrive())
    expect(sheet().textContent).toContain('Join team.example.com?')
  })

  it('says why a link can’t be used', async () => {
    takeJoinLink.mockRejectedValue({ message: 'Use an HTTPS address.' })
    await mount()
    expect(props.onProblem).toHaveBeenCalledWith('Couldn’t open that link. Use an HTTPS address.')
    expect(sheet()).toBeNull()
  })
})
