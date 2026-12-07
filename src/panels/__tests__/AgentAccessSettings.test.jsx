// @vitest-environment jsdom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  agentAccessInfo,
  agentMcpConfig,
  newAgentToken,
  setAgentAccess,
  setAgentPort,
} from '../../vault/vault.js'
import { AgentAccessSettings } from '../AgentAccessSettings.jsx'

vi.mock('../../vault/vault.js', () => ({
  agentAccessInfo: vi.fn(),
  agentMcpConfig: vi.fn(),
  newAgentToken: vi.fn(),
  setAgentAccess: vi.fn(),
  setAgentPort: vi.fn(),
  errorMessage: (error) => error?.message ?? 'Something went wrong. Try again.',
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

let root, container, writeText

const RUNNING = { enabled: true, port: 47700, status: 'running', tokenSaved: true }

async function mount(info = RUNNING) {
  agentAccessInfo.mockResolvedValue(info)
  await act(async () => root.render(<AgentAccessSettings />))
}

beforeEach(() => {
  vi.clearAllMocks()
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  writeText = vi.fn().mockResolvedValue()
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const status = () => container.querySelector('[role="status"]').textContent
const radios = () => [
  ...container.querySelectorAll('[role="radiogroup"][aria-label="Agent access"] [role="radio"]'),
]
const button = (name) =>
  [...container.querySelectorAll('button')].find((each) => each.textContent === name)
const portInput = () => container.querySelector('input')
const type = (input, value) =>
  act(() => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
    setter.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
const click = (element) =>
  act(async () => {
    element.click()
  })

describe('AgentAccessSettings', () => {
  it('shows the switch on, the port and that it is running', async () => {
    await mount()
    expect(container.querySelector('h2').textContent).toBe('Agent access')
    expect(radios().map((radio) => radio.getAttribute('aria-checked'))).toEqual(['true', 'false'])
    expect(status()).toBe('Running on port 47700')
    expect(portInput().value).toBe('47700')
    expect(button('Apply').disabled).toBe(true)
  })

  it('says when the port is in use, and when it is off', async () => {
    await mount({ ...RUNNING, status: 'portInUse' })
    expect(status()).toBe('Port 47700 is in use by another app. Choose another port.')
    act(() => root.unmount())
    root = createRoot(container)
    await mount({ ...RUNNING, enabled: false, status: 'off' })
    expect(status()).toBe('Off')
    expect(radios().map((radio) => radio.getAttribute('aria-checked'))).toEqual(['false', 'true'])
  })

  it('turns agent access off', async () => {
    await mount()
    setAgentAccess.mockResolvedValue({ ...RUNNING, enabled: false, status: 'off' })
    await click(radios()[1])
    expect(setAgentAccess).toHaveBeenCalledWith(false)
    expect(status()).toBe('Off')
    // Picking the state it is in changes nothing.
    await click(radios()[1])
    expect(setAgentAccess).toHaveBeenCalledTimes(1)
  })

  it('moves to a new port, refusing ports out of range', async () => {
    await mount()
    type(portInput(), '80')
    expect(portInput().getAttribute('aria-invalid')).toBe('true')
    expect(container.textContent).toContain('Choose a port from 1024 to 65535.')
    expect(button('Apply').disabled).toBe(true)
    type(portInput(), '65536')
    expect(button('Apply').disabled).toBe(true)

    type(portInput(), '47710')
    expect(button('Apply').disabled).toBe(false)
    setAgentPort.mockResolvedValue({ ...RUNNING, port: 47710 })
    await click(button('Apply'))
    expect(setAgentPort).toHaveBeenCalledWith(47710)
    expect(status()).toBe('Running on port 47710')
    expect(button('Apply').disabled).toBe(true)
  })

  it('copies the MCP config to the clipboard', async () => {
    await mount()
    const config = '{"mcpServers":{"cortexmd":{"type":"http"}}}'
    agentMcpConfig.mockResolvedValue(config)
    await click(button('Copy MCP config'))
    expect(writeText).toHaveBeenCalledWith(config)
    expect(container.textContent).toContain('Copied the MCP config.')
  })

  it('makes a new token and says to copy the config again', async () => {
    await mount()
    newAgentToken.mockResolvedValue(RUNNING)
    await click(button('New token'))
    expect(newAgentToken).toHaveBeenCalled()
    expect(container.textContent).toContain('Copy the MCP config again')
  })

  it('warns that the token lasts this session without a credential store', async () => {
    await mount({ ...RUNNING, tokenSaved: false })
    expect(container.textContent).toContain('the token changes each time CortexMD starts')
  })

  it('shows a failed change beside the controls', async () => {
    await mount()
    setAgentAccess.mockRejectedValue({ code: 'INTERNAL', message: 'Disk full.' })
    await click(radios()[1])
    expect(container.textContent).toContain('Disk full.')
    expect(status()).toBe('Running on port 47700')
  })

  it('offers a retry when the settings cannot be read', async () => {
    agentAccessInfo.mockRejectedValueOnce({ code: 'INTERNAL', message: 'Broken.' })
    await act(async () => root.render(<AgentAccessSettings />))
    expect(container.querySelector('[role="alert"]').textContent).toContain('Broken.')
    agentAccessInfo.mockResolvedValue(RUNNING)
    await click(button('Retry'))
    expect(status()).toBe('Running on port 47700')
  })
})
