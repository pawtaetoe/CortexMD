// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TemplateDialog } from '../TemplateDialog.jsx'
import { newFromTemplate } from '../../vault/vault.js'

vi.mock('../../vault/vault.js', () => ({
  newFromTemplate: vi.fn(),
  errorMessage: (error) => error.message,
}))

globalThis.IS_REACT_ACT_ENVIRONMENT = true

const TEMPLATE = { path: 'server:templates/meeting.md', title: 'Meeting' }
let root, container, onCreated, onClose

beforeEach(() => {
  container = document.body.appendChild(document.createElement('div'))
  root = createRoot(container)
  onCreated = vi.fn()
  onClose = vi.fn()
  newFromTemplate.mockReset()
  act(() => root.render(createElement(TemplateDialog, { template: TEMPLATE, onCreated, onClose })))
})

afterEach(() => {
  act(() => root.unmount())
  container.remove()
})

const input = () => container.querySelector('input')
const submit = () =>
  act(async () =>
    container.querySelector('form').dispatchEvent(new Event('submit', { bubbles: true })),
  )
function type(value) {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set
  act(() => {
    setter.call(input(), value)
    input().dispatchEvent(new Event('input', { bubbles: true }))
  })
}

describe('TemplateDialog', () => {
  it('makes the page from the template with the title typed', async () => {
    newFromTemplate.mockResolvedValue({ path: 'server:sync.md', title: 'Sync' })
    expect(container.querySelector('h2').textContent).toBe('New from “Meeting”')
    type('Sync')
    await submit()
    expect(newFromTemplate).toHaveBeenCalledWith('server:templates/meeting.md', 'Sync')
    expect(onCreated).toHaveBeenCalledWith({ path: 'server:sync.md', title: 'Sync' })
  })

  it('leaves a blank title to the vault, which names it Untitled', async () => {
    newFromTemplate.mockResolvedValue({ path: 'untitled.md', title: 'Untitled' })
    await submit()
    expect(newFromTemplate).toHaveBeenCalledWith('server:templates/meeting.md', '')
  })

  it('says why it failed, keeping the title to try again', async () => {
    newFromTemplate.mockRejectedValue(new Error('The server is unreachable.'))
    type('Sync')
    await submit()
    expect(container.querySelector('[role="alert"]').textContent).toBe('The server is unreachable.')
    expect(input().value).toBe('Sync')
    expect(input().getAttribute('aria-invalid')).toBe('true')
    expect(onCreated).not.toHaveBeenCalled()
  })

  it('closes on Escape, making nothing', () => {
    act(() => input().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })))
    expect(onClose).toHaveBeenCalled()
    expect(newFromTemplate).not.toHaveBeenCalled()
  })
})
